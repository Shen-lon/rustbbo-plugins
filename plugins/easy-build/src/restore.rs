//! Single-flight room changes. Never send a later WIRED save until the
//! previous save is acknowledged and all temporary poses are restored.
use crate::{
    decode, labels,
    placement::{self, Placement},
    plan::Plan,
    pose::Pose,
    preset::{Kind, Location, Preset, Row},
    save,
    staging::Staging,
    supply::Supply,
};
use plugins::prelude::*;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

mod conflicts;
mod recovery;
pub(crate) use recovery::{Decision, Problem};
#[cfg(test)]
mod imported_test;
pub(crate) use conflicts::{Match, VariableAction};
mod links;
#[cfg(test)]
mod links_test;
mod partial;
mod recipe;
mod rotation;
mod validation;
pub(crate) use rotation::Rotation;
#[cfg(test)]
mod xp_test;
pub(crate) use recipe::Recipe;

pub(crate) type Ids = BTreeMap<i32, i32>;
type Variables = BTreeMap<String, String>;

#[derive(Debug, Clone, Copy)]
enum Op {
    Place(usize),
    Save(Kind, usize),
    Refresh,
    Release(usize),
}

enum WriteFailure {
    Local(String),
    Rejected(validation::Rejection),
}

impl From<String> for WriteFailure {
    fn from(reason: String) -> Self {
        Self::Local(reason)
    }
}

enum Ack {
    Staging,
    Waiting(Duration),
    Restore(Result<(), WriteFailure>),
    Finished,
}
struct Write {
    pose: Pose,
    message: Outgoing,
    bytes: Vec<u8>,
    ack: Ack,
    label: String,
}

impl Write {
    fn restore(&mut self, outcome: Result<(), WriteFailure>) {
        self.pose.restore();
        self.ack = Ack::Restore(outcome);
    }
    fn tick(
        &mut self,
        now: Duration,
        row: &Row,
        staging: Option<&Staging>,
        details: &crate::preset::Details,
    ) -> Result<bool, WriteFailure> {
        match &mut self.ack {
            Ack::Staging => match self.pose.step(now, staging, details) {
                Ok(true) => {
                    if let Err(why) = row.check_outside() {
                        self.restore(Err(why.into()));
                    } else {
                        Packets.send(self.message, &self.bytes);
                        self.ack = Ack::Waiting(now + Duration::from_secs(8));
                    }
                }
                Ok(false) => {}
                Err(error) => self.restore(Err(error.into())),
            },
            Ack::Waiting(deadline) if now >= *deadline => {
                self.restore(Err(WriteFailure::Local(
                    "Save timed out. Check this box before retrying.".into(),
                )));
            }
            Ack::Waiting(_) => {}
            Ack::Restore(result) => {
                if self.pose.step(now, staging, details)? {
                    let result = std::mem::replace(result, Ok(()));
                    self.ack = Ack::Finished;
                    return result.map(|()| true);
                }
            }
            Ack::Finished => return Err(WriteFailure::Local("Save already finished.".into())),
        }
        Ok(false)
    }
}

#[derive(Default)]
pub(crate) struct Catalog {
    dependency: links::Dependency,
    room: Option<i32>,
    map: decode::Parents,
    subvariables: BTreeSet<String>,
    hash: Option<i32>,
    deadline: Duration,
    done: bool,
    error: Option<String>,
}

impl Catalog {
    pub(crate) fn finished(&self) -> bool {
        self.done || self.error.is_some()
    }

    pub(crate) fn unavailable(&self, now: Duration) -> bool {
        self.error.is_some() || (!self.done && now >= self.deadline)
    }

    pub(crate) fn request(now: Duration) -> Self {
        Outgoing::WiredGetAllVariablesDiffs.send(0i32);
        Self {
            room: Room.info().map(|r| r.id),
            deadline: now + Duration::from_secs(8),
            ..Default::default()
        }
    }

    pub(crate) fn receive(&mut self, bytes: &[u8]) {
        if self.finished() {
            return;
        }
        match decode::variable_map(bytes) {
            Err(e) => self.error = Some(e),
            Ok(chunk) => {
                if self.hash.is_some_and(|h| h != chunk.hash) || !chunk.removed.is_empty() {
                    self.error = Some("The variable list changed. Retry to reload it.".into());
                    return;
                }
                self.hash = Some(chunk.hash);
                self.deadline = Clock.open_for() + Duration::from_secs(8);
                for (name, parents) in chunk.variables {
                    self.map.entry(name).or_default().extend(parents);
                }
                self.subvariables.extend(chunk.subvariables);
                self.done = chunk.is_last_chunk;
            }
        }
    }
}

enum Task {
    Idle,
    Place(Box<Placement>),
    Write(Box<Write>),
    Read(Catalog),
    Release(Box<Pose>),
}

// Exceptional decisions always require a click, even with automatic skips on.
#[derive(Clone, Copy, PartialEq, Default)]
pub(crate) enum Recovery {
    #[default]
    Normal,
    Ambiguous,
    TriggerDrop,
    TriggerMove,
    Obstruction,
    ExistingTrigger,
    Condition,
    ReturnHelper,
    ReturnSnapshot,
    LeavePlacement,
}

pub(crate) struct Run {
    pub recovery: Recovery,
    pub condition_source: crate::supply::Source,
    pub floor: crate::space::Floor,
    pub terrain: crate::terrain::Terrain,
    pub colors: crate::colors::Colors,
    pub origin: Tile,
    pub base: f32,
    pub floor_base: f32,
    pub helper: Option<Furni>,
    // The active task owns the tile while moving it. Between consecutive
    // operations we keep the same helper, including its original home.
    working: Option<placement::Helper>,
    multiple_spares: bool,
    pub staging: Option<Staging>,
    check_triggers: bool,
    live: Ids,
    // Reverse membership for duplicate confirmations and room removal events.
    confirmed: Ids,
    // A piece moved from elsewhere in the room is not a new placement.
    // Share one ID snapshot across the batch, including any sample pieces.
    prior_floor: Option<BTreeSet<i32>>,
    variables: Variables,
    configured_addons: Ids,
    task: Task,
    cursor: usize,
    pub saved: usize,
    pub paused: Option<String>,
    pub error_code: Option<crate::errors::ErrorCode>,
    pub always_skip: bool,
    choices: recovery::Choices,
    retired: BTreeSet<(Tile, String, bool)>,
    pub skipped: usize,
    pub wired_states: bool,
    skippable: bool,
    skipped_variables: BTreeSet<String>,
    conflicts: conflicts::Conflicts,
    uncertain: BTreeSet<(Tile, String)>,
    removals: partial::Removals,
    /// On cancel let an active snapshot restore itself before discarding it.
    pub stopping: bool,
}

impl Run {
    pub fn needs_spare(&self, recipe: &Recipe) -> bool {
        self.cursor >= recipe.floor_end
            && self.cursor < recipe.steps.len()
            && self.helper.is_none()
            && self.paused.is_none()
            && !self.stopping
            && matches!(self.task, Task::Idle)
    }

    // Switch tools only at operation boundaries, never between a drop
    // and its confirmation or while a WIRED snapshot is in progress.
    pub fn landing(
        &self,
        p: &Preset,
        recipe: &Recipe,
        sizes: &[(i32, i32)],
    ) -> Option<crate::stacker::Landing> {
        if self.paused.is_some() || self.stopping {
            return None;
        }
        match &self.task {
            Task::Place(task) => return task.correction_target(),
            Task::Idle => {}
            _ => return None,
        }
        recipe.landing(
            self.cursor,
            self.origin,
            p,
            sizes,
            self.staging.as_ref().and_then(Staging::anchor),
            matches!(recipe.steps.get(self.cursor), Some(Op::Release(i)) if self.live.contains_key(&p.furni[*i].id)),
        )
    }

    pub fn using_spot(&self, tile: Tile) -> bool {
        self.staging.as_ref().is_some_and(|s| s.contains(tile))
            || matches!(&self.task, Task::Place(task) if task.using_spot(tile))
    }

    pub fn state_timeout(&mut self, active: FurniId) -> bool {
        let Task::Place(task) = &mut self.task else {
            return false;
        };
        !self.stopping
            && self.paused.is_none()
            && self.helper.as_ref().is_some_and(|h| h.id == active)
            && task.state_timeout(active, Clock.open_for())
    }

    pub fn replace_spare(&mut self, f: Furni) -> Result<(), String> {
        let helper = placement::Helper::resume(&f)?;
        match &mut self.task {
            Task::Place(task) => task.resume_helper(helper),
            Task::Release(pose) => pose.replace_helper(helper),
            Task::Write(write) => write.pose.replace_helper(helper),
            Task::Idle | Task::Read(_) => self.working = Some(helper),
        }
        self.multiple_spares = true;
        self.helper = Some(f);
        Ok(())
    }

    pub fn new(origin: Tile, base: f32, helper: Option<Furni>, staging: Option<Staging>) -> Self {
        Self {
            condition_source: Default::default(),
            terrain: Default::default(),
            floor: Default::default(),
            origin,
            base,
            floor_base: base,
            helper,
            working: None,
            multiple_spares: false,
            staging,
            recovery: Recovery::Normal,
            check_triggers: false,
            colors: Default::default(),
            live: Ids::new(),
            confirmed: Ids::new(),
            prior_floor: None,
            variables: Variables::new(),
            configured_addons: Ids::new(),
            task: Task::Idle,
            cursor: 0,
            saved: 0,
            paused: None,
            error_code: None,
            always_skip: false,
            choices: Default::default(),
            retired: BTreeSet::new(),
            skipped: 0,
            wired_states: false,
            skippable: false,
            skipped_variables: BTreeSet::new(),
            conflicts: Default::default(),
            uncertain: BTreeSet::new(),
            removals: Default::default(),
            stopping: false,
        }
    }

    pub fn observe_loan(&mut self, loan: &crate::placement::LoanEvent) {
        if let Task::Place(task) = &mut self.task {
            task.observe_loan(loan);
        }
        if let Some(stage) = &mut self.staging {
            stage.observe_loan(loan);
        }
    }

    pub fn added(&mut self, f: &Furni) {
        self.moved(f);
        let Some(prior) = &mut self.prior_floor else {
            return;
        };
        if f.id.on_wall
            || prior.contains(&f.id.number)
            || self
                .staging
                .as_ref()
                .is_some_and(|s| s.expecting_condition(f))
        {
            return;
        }
        if let Task::Place(task) = &mut self.task
            && task.sent()
        {
            task.added(f)
        } else {
            prior.insert(f.id.number);
        }
    }
    pub fn moved(&mut self, f: &Furni) {
        if Kind::from_code(&f.class.code) == Some(Kind::Trigger)
            && !self
                .staging
                .as_ref()
                .is_some_and(|s| f.tile.is_some_and(|t| s.contains(t)))
        {
            self.check_triggers = true;
        }
        if let Some(stage) = &mut self.staging {
            stage.changed(f);
        }
    }
    pub fn gone(&mut self, f: &OwnedFurni) {
        if let Some(stage) = &mut self.staging {
            stage.condition_gone(f);
        }
        if let Task::Place(task) = &mut self.task {
            task.gone(f)
        }
    }
    pub fn removed(&mut self, f: &Furni) {
        if let Some(stage) = &mut self.staging {
            stage.removed(f);
        }
        if !f.id.on_wall
            && let Some(prior) = &mut self.prior_floor
        {
            prior.remove(&f.id.number);
        }
        if !f.id.on_wall
            && let Some(&saved) = self.confirmed.get(&f.id.number)
            && self.live.remove(&saved).is_some()
        {
            // Detach immediately. A later drop with the same room ID must
            // never inherit links or a snapshot from this confirmation.
            self.colors.remove(f.id.number);
            self.configured_addons.remove(&saved);
            if let Some(stage) = &mut self.staging {
                stage.release(f.id.number);
            }
            if let Task::Write(w) = &mut self.task {
                w.pose.forget_removed(f.id);
            }
            if !self.stopping {
                self.removals.missing.insert(saved);
                if self.removals.pending == 0 {
                    self.removals.previous = self.paused.take();
                }
                self.removals.pending += 1;
                let name = crate::labels::name(f);
                let mut label = if name == f.class.code {
                    format!("{name} · #{}", f.id.number)
                } else {
                    format!("{name} · #{} ({})", f.id.number, f.class.code)
                };
                if self.removals.pending > 1 {
                    label.push_str(&format!(" (+{})", self.removals.pending - 1));
                }
                self.paused = Some(label);
            }
        }
    }
    pub fn receive(&mut self, packet: &PacketIn) {
        match (&mut self.task, packet.name) {
            (Task::Read(c), Incoming::WiredAllVariablesDiffs) => c.receive(&packet.body),
            (Task::Write(w), Incoming::WiredSaveSuccess) if matches!(w.ack, Ack::Waiting(_)) => {
                w.restore(Ok(()))
            }
            (Task::Write(w), Incoming::WiredValidationError)
                if matches!(w.ack, Ack::Waiting(_)) =>
            {
                w.restore(Err(WriteFailure::Rejected(validation::Rejection::read(
                    packet,
                ))));
            }
            _ => {}
        }
    }

    // A previous choice to skip ordinary placement errors never authorizes
    // skipping a WIRED write, a catalog refresh or a parked trigger.
    pub fn review(&self, recipe: &Recipe, p: &Preset) -> Option<&'static str> {
        if self.lost_item() {
            return Some("Furniture removed");
        }
        if self.conflicts.pending.is_some() {
            return Some("Variable name already exists");
        }
        match self.recovery {
            Recovery::Obstruction | Recovery::ExistingTrigger => {
                return Some("Trigger area blocked");
            }
            Recovery::Ambiguous => return Some("Placement unclear"),
            Recovery::ReturnHelper | Recovery::ReturnSnapshot | Recovery::LeavePlacement => {
                return Some("Furniture needs attention");
            }
            _ => {}
        }
        if self
            .staging
            .as_ref()
            .and_then(Staging::condition_tile)
            .is_some()
        {
            return Some("Trigger condition placement failed");
        }
        match recipe.steps.get(self.cursor)? {
            Op::Place(i) if p.furni[*i].is_trigger() => Some("Trigger placement failed"),
            Op::Release(_) => Some("Trigger move failed"),
            Op::Save(..) => Some("WIRED setup failed"),
            Op::Refresh => Some("Check variable links"),
            _ => None,
        }
    }

    pub fn check_triggers_next(&mut self) {
        self.check_triggers = true;
    }

    pub fn accept_warning(&mut self, p: &Preset, recipe: &Recipe) {
        if self.paused.is_none() || self.lost_item() || self.choosing_variable() {
            return;
        }
        match self.recovery {
            Recovery::Normal => return,
            Recovery::ExistingTrigger => self.check_triggers = false,
            Recovery::Obstruction => {
                if let Some(stage) = &mut self.staging {
                    stage.accept_obstruction();
                }
            }
            Recovery::Condition => {
                if let Some(stage) = &mut self.staging {
                    stage.skip_condition();
                }
            }
            Recovery::ReturnHelper => self.working = None,
            Recovery::ReturnSnapshot => {
                if let Task::Write(w) = &mut self.task {
                    // Preserve the receipt. Finish restoring without ever resending it.
                    w.pose.leave_in_place();
                }
            }
            Recovery::TriggerMove
            | Recovery::TriggerDrop
            | Recovery::Ambiguous
            | Recovery::LeavePlacement => {
                if let Some(&Op::Place(i)) = recipe.steps.get(self.cursor) {
                    self.removals.missing.insert(p.furni[i].id);
                    self.recheck_dependencies(p, recipe);
                }
                self.skippable = true;
                self.advance_skip(p, recipe);
            }
        }
        self.recovery = Recovery::Normal;
        self.paused = None;
    }

    pub fn variable_skip_hint(&self) -> Option<&'static str> {
        let Task::Read(catalog) = &self.task else {
            return None;
        };
        Some(match &catalog.dependency {
            links::Dependency::Catalog => {
                "Skip leaves every remaining WIRED that needs a variable link unconfigured."
            }
            links::Dependency::Parent(_) => {
                "Skip leaves only WIREDs that need this variable unconfigured."
            }
            links::Dependency::Field(_) => {
                "Skip leaves only WIREDs that need this field unconfigured."
            }
        })
    }

    pub fn skip_pending(&self) -> bool {
        self.paused.is_some()
            && self.skippable
            && self.recovery == Recovery::Normal
            && !self.stopping
            && !self.lost_item()
            && self.conflicts.pending.is_none()
    }

    pub fn can_skip(&self) -> bool {
        self.skip_pending() && !matches!(&self.task, Task::Place(t) if !t.helper_ready())
    }

    pub fn skip(&mut self, p: &Preset, recipe: &Recipe) -> bool {
        self.can_skip() && self.advance_skip(p, recipe)
    }

    fn advance_skip(&mut self, p: &Preset, recipe: &Recipe) -> bool {
        let Some(&op) = recipe.steps.get(self.cursor) else {
            return false;
        };
        if let Task::Place(t) = &self.task
            && t.sent()
            && t.live().is_none()
        {
            // A late drop has no request ID. Don't let it become another
            // identical item's room ID at this location.
            self.uncertain.insert(t.destination());
        }
        if let Op::Save(Kind::Variable, i) = op {
            self.skipped_variables
                .insert(p.wired.variables[i].config.clone());
        }
        let reason = self.paused.take().unwrap();
        let validation = self.error_code.take().is_some();
        if !matches!(op, Op::Refresh) {
            let label = labels::describe(&self.status(recipe, p), self.active_code(recipe, p));
            if validation || reason.starts_with(&label) {
                Chat.notice(format!("Skipped. {reason}"));
            } else {
                Chat.notice(format!("Skipped. {label}. {reason}"));
            }
        }
        self.skippable = false;
        // A refresh is a prerequisite, not a WIRED save. Keep the complete
        // reply and resolve again for the remaining consumers on the next tick.
        // Each excluded save is counted at its own position in the queue.
        if let (Op::Refresh, Task::Read(catalog)) = (op, &self.task) {
            let name = catalog.dependency.name(recipe);
            let mut count = 0;
            for step in &recipe.steps[self.cursor..] {
                let Op::Save(kind, i) = *step else { continue };
                let (row, class) = recipe.row(p, kind, i);
                if !self.removals.blocked.contains(&row.wired_id)
                    && class != "wf_var_reference"
                    && row
                        .variable_ids
                        .iter()
                        .any(|id| catalog.dependency.affects(id))
                {
                    self.conflicts.skipped.insert(row.wired_id);
                    count += 1;
                }
            }
            match (name, count) {
                (Some(name), 1) => Chat.notice(format!("Skipped one WIRED linked to ‘{name}’.")),
                (Some(name), _) => {
                    Chat.notice(format!("Skipped {count} WIREDs linked to ‘{name}’."))
                }
                (None, _) => Chat.notice(format!(
                    "Skipped settings for {count} WIREDs with missing links."
                )),
            }
            self.recheck_dependencies(p, recipe);
            if !self.removals.skip_refresh {
                return true;
            }
        }
        self.skipped += usize::from(!matches!(op, Op::Refresh));
        self.cursor += 1;
        self.task = Task::Idle;
        true
    }

    pub fn retry(&mut self) {
        if self.lost_item() || self.conflicts.pending.is_some() {
            return;
        }
        self.paused = None;
        self.error_code = None;
        match &mut self.task {
            Task::Place(t) => t.retry(),
            Task::Read(_) => self.task = Task::Idle,
            _ => {}
        }
    }

    pub fn cancel(&mut self) -> bool {
        if let Some(mut helper) = self.working.take() {
            helper.cancel();
        }
        match &mut self.task {
            Task::Write(w) if !self.stopping => {
                self.stopping = true;
                self.paused = None;
                if matches!(w.ack, Ack::Staging) {
                    w.restore(Ok(()))
                }
                return false;
            }
            Task::Write(w) => w.pose.cancel(),
            Task::Place(t) => {
                if !self.stopping && t.stop_change() {
                    self.stopping = true;
                    self.paused = None;
                    return false;
                }
                t.cancel()
            }
            Task::Release(t) => t.cancel(),
            _ => {}
        }
        true
    }

    pub fn summary(&self) -> String {
        let label = if self.saved == 1 { "WIRED" } else { "WIREDs" };
        let mut summary = format!("{} placed, {} {label} saved", self.live.len(), self.saved);
        if !self.conflicts.reused.is_empty() {
            summary.push_str(&format!(", {} reused", self.conflicts.reused.len()));
        }
        if self.skipped > 0 {
            summary.push_str(&format!(", {} skipped", self.skipped));
        }
        if let Some(stage) = &self.staging
            && stage.count() > 0
            && let Some(anchor) = stage.anchor()
        {
            summary.push_str(&format!(
                ", {} parked at ({}, {})",
                stage.count(),
                anchor.x,
                anchor.y
            ));
        }
        summary
    }
    pub(crate) fn next_drop(&self, recipe: &Recipe) -> Option<usize> {
        if !self.stopping
            && self.paused.is_none()
            && matches!(self.task, Task::Idle)
            && let Some(Op::Place(i)) = recipe.steps.get(self.cursor)
        {
            Some(*i)
        } else {
            None
        }
    }

    /// Replace writes a contiguous group of pattern pieces per original.
    /// Use the confirmed live IDs, never a class or tile search, for pickup.
    pub fn verified_replacements(
        &self,
        p: &Preset,
        job: &crate::mover::Replacement,
        details: &crate::preset::Details,
    ) -> Option<BTreeMap<FurniId, Vec<Furni>>> {
        let originals = &job.originals;
        if originals.is_empty()
            || p.furni.is_empty()
            || !(p.furni.len().is_multiple_of(originals.len())
                || originals.len().is_multiple_of(p.furni.len()))
            || self.live.len() != p.furni.len()
        {
            return None;
        }
        let mut live: BTreeMap<_, _> = Furniture
            .all()
            .into_iter()
            .filter(|f| !f.id.on_wall)
            .map(|f| (f.id.number, f))
            .collect();
        // Removing the originals from this map prevents an old ID from
        // ever counting as the new item, even for same-type replacements.
        for old in originals {
            if !job.matches_original(old, live.remove(&old.id.number).as_ref()) {
                return None;
            }
        }
        let mut groups = BTreeMap::new();
        let size = (p.furni.len() / originals.len()).max(1);
        let width = (originals.len() / p.furni.len()).max(1);
        for (old_group, pieces) in originals
            .chunks_exact(width)
            .zip(p.furni.chunks_exact(size))
        {
            let mut verified = Vec::with_capacity(size);
            for item in pieces {
                let id = self.live.get(&item.id)?;
                let f = live.remove(id)?;
                let at = Tile {
                    x: self.origin.x + item.location.x,
                    y: self.origin.y + item.location.y,
                };
                if f.class.code != item.class_name
                    || f.direction as u8 != item.rotation
                    || !placement::at_height(f.height, self.base + item.location.z)
                    || f.tile != Some(at)
                    || item
                        .saved_state()
                        .ok()?
                        .zip(crate::details::live_state(&f, details))
                        .is_some_and(|(wanted, actual)| wanted != actual)
                {
                    return None;
                }
                verified.push(f);
            }
            for old in old_group {
                groups.insert(old.id, verified.clone());
            }
        }
        Some(groups)
    }
    pub fn progress(&self, recipe: &Recipe) -> crate::progress::Progress {
        crate::progress::Progress::new(self.cursor, recipe.steps.len())
    }
    pub fn active_code<'a>(&self, recipe: &Recipe, p: &'a Preset) -> Option<&'a str> {
        if self
            .staging
            .as_ref()
            .and_then(Staging::condition_tile)
            .is_some()
        {
            return Some(crate::staging::CONDITION);
        }
        match *recipe.steps.get(self.cursor)? {
            Op::Place(i) | Op::Release(i) => Some(&p.furni[i].class_name),
            Op::Save(k, i) => Some(recipe.row(p, k, i).1),
            Op::Refresh => None,
        }
    }
    pub fn status(&self, recipe: &Recipe, p: &Preset) -> String {
        if self.stopping {
            return "Restoring snapshot furniture…".into();
        }
        if let Some(at) = self.staging.as_ref().and_then(Staging::condition_tile) {
            return format!(
                "Placing {} on the trigger tile at ({}, {}).",
                crate::staging::CONDITION,
                at.x,
                at.y
            );
        }
        if let Some(Op::Release(i)) = recipe.steps.get(self.cursor) {
            let f = &p.furni[*i];
            let id = self.live.get(&f.id).copied().unwrap_or_default();
            return format!(
                "Moving {}, room ID {id} to ({}, {}), Z {:.2}",
                f.class_name,
                self.origin.x + f.location.x,
                self.origin.y + f.location.y,
                self.base + f.location.z
            );
        }
        match &self.task {
            Task::Place(t) => t.status(),
            Task::Write(w) => w.label.clone(),
            Task::Read(_) => "Checking room variables…".into(),
            Task::Release(_) => "Moving triggers…".into(),
            Task::Idle => match recipe.steps.get(self.cursor) {
                Some(Op::Place(i)) if placement::saved_stack(&p.furni[*i]) => {
                    format!("Placing saved stack tile {}", p.furni[*i].class_name)
                }
                Some(Op::Place(i)) => format!("Placing {}", p.furni[*i].class_name),
                Some(Op::Save(k, i)) => format!("Setting up {}", recipe.row(p, *k, *i).1),
                Some(Op::Refresh) => "Refreshing room variables…".into(),
                Some(Op::Release(_)) => "Moving triggers…".into(),
                None => "Finishing…".into(),
            },
        }
    }

    fn verify_staging(
        &mut self,
        op: Op,
        p: &Preset,
        recipe: &Recipe,
        floor: &crate::space::Floor,
    ) -> Result<(), String> {
        if recipe.trigger_count > 0 && self.cursor >= recipe.floor_end {
            let stage = self
                .staging
                .as_ref()
                .ok_or("Choose a spot for the triggers before starting.")?;
            let required = if self.helper.is_some() {
                1
            } else {
                recipe.trigger_count
            };
            if stage.tiles.len() != required {
                return Err("Choose a level spot with enough space for all the triggers.".into());
            }
        }
        if self.check_triggers && !self.stopping && !matches!(op, Op::Release(_)) {
            recipe
                .check_existing_triggers(self.origin, floor)
                .inspect_err(|_| self.recovery = Recovery::ExistingTrigger)?;
            self.check_triggers = false;
        }
        // Check the live set between operations. During a drop or move the
        // arriving/departing ID is reconciled by that task's acknowledgement.
        if !self.stopping
            && let Some(stage) = self.staging.as_mut()
        {
            self.recovery = Recovery::Obstruction;
            if matches!(self.task, Task::Idle) {
                let verify = match op {
                    Op::Place(i) => p.furni[i].is_trigger(),
                    Op::Release(_) | Op::Save(..) => true,
                    Op::Refresh => false,
                };
                if self.working.is_some() && matches!(op, Op::Place(_)) {
                    stage.preparing(self.helper.as_ref().map(|f| f.id), floor)?;
                } else {
                    stage.check(verify, floor)?;
                }
            } else if matches!((&self.task, op), (Task::Place(t), Op::Place(i)) if !t.sent() && p.furni[i].is_trigger())
            {
                stage.preparing(self.helper.as_ref().map(|f| f.id), floor)?;
            } else if matches!(&self.task, Task::Write(w) if matches!(w.ack, Ack::Staging)) {
                stage.check(false, floor)?;
            }
            self.recovery = Recovery::Normal;
        }
        Ok(())
    }

    fn start_task(
        &mut self,
        op: Op,
        p: &Preset,
        recipe: &Recipe,
        inventory: &[Supply],
        now: Duration,
    ) -> Result<Task, String> {
        let parking = self.staging.as_ref().and_then(Staging::anchor);
        Ok(match op {
            Op::Place(i) => {
                let f = &p.furni[i];
                self.skippable = true;
                let supply = self.choices.item(i, inventory);
                let mut task = if placement::floor_first(&f.class_name) {
                    supply.start(f, self.origin, self.floor_base, None)?
                } else if f.is_trigger() {
                    let stage = self.staging.as_ref().ok_or("Missing staging area.")?;
                    let tile = stage.next_slot()?;
                    let mut parked = f.clone();
                    parked.location = Location { x: 0, y: 0, z: 0.0 };
                    // Use the chosen floor Z for the whole batch. A helper may
                    // cover this one square only while parking the next trigger.
                    supply.start(&parked, tile, stage.height, self.helper.as_ref())?
                } else {
                    let mut task = supply.start(f, self.origin, self.base, self.helper.as_ref())?;
                    task.exclude(parking);
                    task
                };
                if (!self.uncertain.is_empty() && self.uncertain.contains(&task.destination()))
                    || (!self.retired.is_empty()
                        && self.retired.contains(&(
                            task.destination().0,
                            f.class_name.clone(),
                            task.is_club(),
                        )))
                {
                    return Err(format!(
                        "An earlier {} drop here is still unconfirmed.",
                        f.class_name
                    ));
                }
                task.wired_state = self.wired_states;
                task.avoid_late(&self.uncertain);
                if let Some(helper) = self.working.take() {
                    task.resume_helper(helper);
                }
                self.skippable = false;
                Task::Place(Box::new(task))
            }
            Op::Release(i) => {
                // Release steps come after all saves. A deliberate skip advances
                // the cursor just like a receipt, but must not prevent movement.
                if self.stopping || self.lost_item() {
                    return Err(
                        "Triggers must stay parked until all WIRED saves are confirmed.".into(),
                    );
                }
                let f = &p.furni[i];
                let stage = self.staging.as_ref().ok_or("Missing staging area.")?;
                let id = *self
                    .live
                    .get(&f.id)
                    .ok_or("Trigger has no confirmed parking ID.")?;
                Task::Release(Box::new(Pose::release(
                    f,
                    id,
                    stage.slot(id)?,
                    stage.height,
                    self.origin,
                    self.base,
                    self.helper.as_ref(),
                )?))
            }
            Op::Save(kind, i) => {
                self.skippable = true;
                let (row, class) = recipe.row(p, kind, i);
                if !self.live.contains_key(&row.wired_id) {
                    return Err("The WIRED box is missing. Check its position in the room.".into());
                }
                let bindings = recipe
                    .bindings
                    .get(&row.wired_id)
                    .map_or(&[][..], Vec::as_slice);
                let (message, bytes) = save::build(
                    kind,
                    class,
                    row,
                    bindings,
                    &self.live,
                    &self.variables,
                    self.origin,
                    self.base,
                )
                .map_err(|why| {
                    recipe.write_error(p, Some(self.origin), row, class, &self.variables, why)
                })?;
                let mut pose = Pose::new(
                    bindings,
                    &self.live,
                    self.origin,
                    self.base,
                    self.floor_base,
                    self.helper.as_ref(),
                )?;
                pose.exclude(parking);
                self.skippable = false;
                Task::Write(Box::new(Write {
                    pose,
                    message,
                    bytes,
                    ack: Ack::Staging,
                    label: {
                        let at = &p.furni[recipe.members[&row.wired_id]].location;
                        format!(
                            "Setting up {class} at ({}, {})",
                            self.origin.x + at.x,
                            self.origin.y + at.y
                        )
                    },
                }))
            }
            Op::Refresh => Task::Read(Catalog::request(now)),
        })
    }

    #[cfg(test)]
    pub fn tick(
        &mut self,
        p: &Preset,
        recipe: &Recipe,
        inventory: &[Supply],
    ) -> Result<bool, String> {
        self.tick_with_details(p, recipe, inventory, &Default::default())
    }

    pub fn tick_with_details(
        &mut self,
        p: &Preset,
        recipe: &Recipe,
        inventory: &[Supply],
        details: &crate::preset::Details,
    ) -> Result<bool, String> {
        if self.paused.is_some() {
            // A helper returning home may make a paused placement safe to skip.
            if self.always_skip && self.review(recipe, p).is_none() {
                self.skip(p, recipe);
            }
            return Ok(false);
        }
        // A failure must opt in to a skip or a specific warning.
        self.recovery = Recovery::Normal;
        self.skippable = false;
        let now = Clock.open_for();
        // A failed task can be skipped before it takes the previous tile.
        // Never let that bypass cleanup at the end of a placement batch.
        if !matches!(
            recipe.steps.get(self.cursor),
            Some(Op::Place(_) | Op::Release(_))
        ) && let Some(helper) = &mut self.working
        {
            if !helper
                .restore(now)
                .inspect_err(|_| self.recovery = Recovery::ReturnHelper)?
            {
                return Ok(false);
            }
            self.working = None;
        }
        let Some(&op) = recipe.steps.get(self.cursor) else {
            return Ok(true);
        };
        if self.removals.excludes(op, recipe, p) {
            match &mut self.task {
                // A sent write still owns the next receipt. Drain it and
                // restore surviving snapshot items before advancing.
                Task::Write(w) => {
                    if matches!(w.ack, Ack::Staging) {
                        w.restore(Ok(()));
                    }
                }
                _ => {
                    if let Task::Release(pose) = &mut self.task {
                        pose.cancel();
                    }
                    if matches!(op, Op::Save(..)) {
                        self.skipped += 1;
                    }
                    self.task = Task::Idle;
                    self.cursor += 1;
                    return Ok(false);
                }
            }
        }
        if let Op::Release(i) = op
            && self.skipped > 0
            && !self.live.contains_key(&p.furni[i].id)
        {
            // The drop itself was skipped. No confirmed tile exists to move.
            // Leave all other release steps and final helper cleanup intact.
            self.cursor += 1;
            return Ok(false);
        }
        let next = recipe.steps.get(self.cursor + 1);
        let floor = self.floor.clone();
        // All saved drops and helper restoration precede the first WIRED
        // write. Keep the cursor here until the temporary drop is confirmed.
        if !self.stopping
            && matches!(op, Op::Save(..) | Op::Refresh)
            && matches!(self.task, Task::Idle)
            && let Some(stage) = &mut self.staging
            && let Some(prior) = &self.prior_floor
            && !stage
                .prepare_conditions(self.condition_source, now, prior, &floor)
                .inspect_err(|_| {
                    self.recovery = if stage.condition_tile().is_some() {
                        Recovery::Condition
                    } else {
                        Recovery::Obstruction
                    }
                })?
        {
            return Ok(false);
        }
        self.verify_staging(op, p, recipe, &floor)?;
        if matches!(self.task, Task::Idle) {
            self.task = self
                .start_task(op, p, recipe, inventory, now)
                .inspect_err(|_| {
                    if matches!(op, Op::Release(_)) {
                        self.recovery = Recovery::TriggerMove;
                    }
                })?;
            match &mut self.task {
                Task::Write(w) => w.pose.floor = Some(self.floor.clone()),
                Task::Release(pose) => pose.floor = Some(self.floor.clone()),
                _ => {}
            }
        }
        match (&mut self.task, op) {
            (Task::Place(t), Op::Place(i)) => {
                let f = &p.furni[i];
                // Run::new is also used to preview the order without a room.
                // Read the initial IDs only when the first placement starts.
                let prior = self.prior_floor.get_or_insert_with(|| {
                    floor
                        .items()
                        .iter()
                        .filter(|f| !f.id.on_wall)
                        .map(|f| f.id.number)
                        .collect()
                });
                // At the end, pick up a shared tool directly. Its home may
                // now hold the smaller spare. Still restore before WIRED.
                let more = !self.stopping
                    && (matches!(next, Some(Op::Place(j)) if self.multiple_spares || !placement::saved_stack(&p.furni[*j]))
                        || (next.is_none() && self.multiple_spares));
                let Some(id) = t
                    .batch_step(
                        now,
                        more,
                        placement::BatchContext {
                            staging: self.staging.as_ref(),
                            terrain: Some(&self.terrain),
                            prior: Some(prior),
                            floor: &floor,
                            details,
                        },
                    )
                    .inspect_err(|_| {
                        self.recovery = if t.ambiguous() {
                            Recovery::Ambiguous
                        } else if f.is_trigger() && t.sent() {
                            Recovery::TriggerDrop
                        } else if !t.helper_ready() {
                            Recovery::LeavePlacement
                        } else {
                            self.skippable = true;
                            Recovery::Normal
                        };
                    })?
                else {
                    return Ok(false);
                };
                if self.stopping {
                    return Ok(true);
                }
                if self.confirmed.contains_key(&id) {
                    t.reject_id(id);
                    self.recovery = Recovery::Ambiguous;
                    return Err(format!(
                        "Room ID {id} already belongs to another placement. Check the tile."
                    ));
                }
                self.skippable = true;
                placement::apply_extras(
                    &mut self.colors,
                    id,
                    &f.class_name,
                    recipe.extras.ads.get(&i).map(|&idx| &p.ads[idx]),
                    recipe
                        .extras
                        .colors
                        .get(&i)
                        .map(|&idx| &p.recolorables[idx]),
                )
                .inspect_err(|_| t.cancel())?;
                self.skippable = false;
                if t.changed_source() {
                    let (at, code) = t.destination();
                    self.retired.insert((at, code, !t.is_club()));
                }
                self.live.insert(f.id, id);
                self.confirmed.insert(id, f.id);
                prior.insert(id);
                if f.is_trigger() {
                    self.staging
                        .as_mut()
                        .ok_or("Missing staging area.")?
                        .confirm(id, Direction::ALL[f.rotation as usize])?;
                }
                if more {
                    self.working = t.take_helper();
                }
            }
            (Task::Release(pose), Op::Release(i)) => {
                let id = self.live[&p.furni[i].id];
                if !pose
                    .release_step(
                        now,
                        &mut self.working,
                        matches!(next, Some(Op::Release(_)))
                            || (next.is_none() && self.multiple_spares),
                    )
                    .map_err(|e| {
                        self.recovery = Recovery::TriggerMove;
                        format!("Trigger {id}. {e}")
                    })?
                {
                    return Ok(false);
                }
                self.staging
                    .as_mut()
                    .ok_or("Missing staging area.")?
                    .release(id);
            }
            (Task::Write(w), Op::Save(kind, i)) => {
                let row = recipe.row(p, kind, i).0;
                match w.tick(now, row, self.staging.as_ref(), details) {
                    Ok(false) => return Ok(false),
                    Ok(true) | Err(_)
                        if matches!(w.ack, Ack::Finished)
                            && self.removals.blocked.contains(&row.wired_id) =>
                    {
                        self.skipped += 1;
                    }
                    Ok(true) => {
                        self.saved += 1;
                        if kind == Kind::Addon
                            && let Some(&id) = self.live.get(&row.wired_id)
                        {
                            self.configured_addons.insert(row.wired_id, id);
                        }
                    }
                    Err(WriteFailure::Rejected(rejection))
                        if kind == Kind::Variable
                            && matches!(w.ack, Ack::Finished)
                            && !self.stopping
                            && rejection.key == "wiredfurni.error.variables.name_uniq" =>
                    {
                        // The server rejected the name. Never infer a conflict
                        // from a timeout, another validation key or a failed pose.
                        self.task = Task::Read(Catalog::request(now));
                        return Err(self.conflicts.pause(p, recipe, i));
                    }
                    Err(why) => {
                        let label = w.label.clone();
                        if matches!(w.ack, Ack::Restore(_)) {
                            self.recovery = Recovery::ReturnSnapshot;
                        }
                        if matches!(w.ack, Ack::Finished) {
                            self.task = Task::Idle;
                            self.skippable = true;
                            if self.stopping {
                                return Ok(true);
                            }
                        }
                        return Err(match why {
                            WriteFailure::Local(error) => format!("{label}. {error}"),
                            WriteFailure::Rejected(rejection) => {
                                let message =
                                    self.rejection_message(p, recipe, kind, i, &rejection);
                                self.error_code = Some(crate::errors::ErrorCode {
                                    key: rejection.key,
                                    expanded: false,
                                });
                                message
                            }
                        });
                    }
                }
                if self.stopping {
                    return Ok(true);
                }
            }
            (Task::Read(c), Op::Refresh) => {
                self.skippable = true;
                if let Some(why) = &c.error {
                    return Err(why.clone());
                }
                if !c.done {
                    if now >= c.deadline {
                        return Err(
                            "The room did not send all its variables. Choose Retry to check again."
                                .into(),
                        );
                    }
                    return Ok(false);
                }
                self.conflicts.verify(c, p, recipe)?;
                let notices = recipe
                    .resolve(
                        p,
                        c,
                        &mut self.variables,
                        &self.skipped_variables,
                        &self.configured_addons,
                        &self.removals.blocked,
                    )
                    .map_err(|failure| {
                        c.dependency = failure.dependency;
                        recipe.link_message(p, self.origin, failure.wired_id, &failure.message)
                    })?;
                for message in notices {
                    Chat.notice(message);
                }
                self.skippable = false;
            }
            _ => return Err("The paste step changed unexpectedly.".into()),
        }
        self.cursor += 1;
        self.task = Task::Idle;
        Ok(self.cursor == recipe.steps.len())
    }
}

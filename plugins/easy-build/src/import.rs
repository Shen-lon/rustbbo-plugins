//! Paste preview, source checks and one-click placement.
use crate::{
    area::Area,
    club::Club,
    errors,
    placement::{self, Placement},
    plan,
    preset::Preset,
    preview::{self, Ghosts},
    reader::Reader,
    restore::{Recipe, Run},
    staging::Staging,
    style::Style,
    supply::{Cart, Options, Source, Stock},
};
use plugins::prelude::*;
mod adjust;
mod availability;
mod execution;
mod ground;
mod inventory_rules;
mod location;
mod overlay;
mod support;
mod view;
mod whole;

#[derive(Clone, Copy, PartialEq)]
enum Stage {
    Reading,
    Plan,
    Prepare,
    Validate,
    Inventory,
    Stock,
    Club,
    Allocate,
    Missing,
    Partial,
    Preview,
    Whole,
    Check,
    Ready,
    PrepareSpare,
    Drop,
    Run,
    Return,
    End,
}
#[derive(Clone, Copy, PartialEq)]
enum Picking {
    None,
    Origin,
    Helper,
    Area,
}

// Keep the full layout available for a new check or a change of source.
// The active preset and recipe always describe exactly the previewed items.
struct Partial {
    original: Preset,
    recipe: Recipe,
    options: Options,
    items: usize,
    settings: usize,
    no_spare: bool,
}

/// The last fully validated document. Never cache room IDs assigned during a
/// paste, the cart, the destination, trigger staging or the temporary tile.
pub(crate) struct Prepared {
    room: i32,
    keep_links: bool,
    skipped_foreign_links: bool,
    bytes: Vec<u8>,
    preset: Preset,
    recipe: Recipe,
}

pub(crate) struct Import {
    room: i32,
    options: Options,
    keep_links: bool,
    skipped_foreign_links: bool,
    file: String,
    stage: Stage,
    message: String,
    trigger_review: Option<crate::restore::Recovery>,
    accepted_trigger: bool,
    accepted_area: bool,
    pub room_style: crate::floorplan::RoomStyle,
    door: crate::floorplan::DoorEditor,
    whole: whole::Whole,
    floor_wait: Option<Duration>,
    reader: Option<Reader>,
    eta: crate::progress::Eta,
    validated: Option<Vec<u8>>,
    reusing: bool,
    repeat: bool,
    finished: bool,
    pub replacement: Option<crate::mover::Replacement>,
    collect_confirmed: bool,
    color_deadline: Option<Duration>,
    pub wired_states: bool,
    wall_page: usize,
    pub wall_restore: crate::walls::Restore,
    pub automatic: bool,
    pub terrain: crate::terrain::Terrain,
    direct: bool,
    preset: Preset,
    plan: Option<plan::Plan>,
    recipe: Recipe,
    inventory: Vec<OwnedFurni>,
    rules: inventory_rules::Rules,
    rotation: crate::restore::Rotation,
    stock: Stock,
    inventory_wait: Option<Duration>,
    cart: Cart,
    partial: Option<Box<Partial>>,
    estimated_usage: Option<i32>,
    picker: Picking,
    expires: Duration,
    anchor: Option<Tile>,
    requested: Option<Tile>,
    coords: [String; 2],
    adjust: adjust::Adjust,
    ground: ground::Ground,
    floor: crate::space::Floor,
    ghosts: Ghosts,
    replacement_bounds: Option<Area>,
    originals_hidden: bool,
    flat_ghosts: bool,
    show_options: bool,
    show_info: bool,
    missing_page: usize,
    show_heights: bool,
    checked: i32,
    base: f32,
    helper: Option<Furni>,
    parking: Option<Tile>,
    staging: Option<Staging>,
    temporary: bool,
    kit: crate::stacker::Kit,
    stopping_drop: bool,
    dropping: Option<Placement>,
    run: Option<Run>,
    picking_up: Option<(FurniId, Duration)>,
}

pub(crate) fn allowed(info: &RoomInfo) -> bool {
    info.can_build() && Wired.can_edit()
}

impl Import {
    pub fn new(
        info: RoomInfo,
        options: Options,
        file: String,
        bytes: Vec<u8>,
        keep_links: bool,
        cached: Option<Box<Prepared>>,
    ) -> Result<Self, String> {
        let cached =
            cached.filter(|p| p.room == info.id && p.keep_links == keep_links && p.bytes == bytes);
        let reusing = cached.is_some();
        let skipped_foreign_links = cached.as_ref().is_some_and(|p| p.skipped_foreign_links);
        let (reader, validated, preset, recipe) = match cached {
            Some(p) => (None, Some(bytes), p.preset, p.recipe),
            None => (
                Some(Reader::new(bytes)?),
                None,
                Preset::default(),
                Recipe::default(),
            ),
        };
        Ok(Self {
            room: info.id,
            options,
            keep_links,
            skipped_foreign_links,
            file,
            stage: if reusing {
                Stage::Inventory
            } else {
                Stage::Reading
            },
            message: String::new(),
            trigger_review: None,
            accepted_trigger: false,
            accepted_area: false,
            room_style: Default::default(),
            door: Default::default(),
            whole: Default::default(),
            floor_wait: None,
            reader,
            eta: Default::default(),
            validated,
            reusing,
            repeat: false,
            finished: false,
            replacement: None,
            collect_confirmed: false,
            color_deadline: None,
            wired_states: false,
            wall_page: 0,
            wall_restore: Default::default(),
            automatic: false,
            terrain: Default::default(),
            direct: false,
            preset,
            plan: None,
            recipe,
            inventory: Vec::new(),
            rules: Default::default(),
            rotation: Default::default(),
            stock: Stock::default(),
            inventory_wait: None,
            cart: Cart::default(),
            partial: None,
            estimated_usage: None,
            picker: Picking::None,
            expires: Duration::ZERO,
            anchor: None,
            requested: None,
            coords: Default::default(),
            adjust: Default::default(),
            ground: Default::default(),
            floor: Default::default(),
            ghosts: Ghosts::default(),
            replacement_bounds: None,
            originals_hidden: false,
            flat_ghosts: false,
            show_options: false,
            show_info: false,
            missing_page: 0,
            show_heights: false,
            checked: 0,
            base: f32::INFINITY,
            helper: None,
            parking: None,
            staging: None,
            temporary: false,
            kit: Default::default(),
            stopping_drop: false,
            dropping: None,
            run: None,
            picking_up: None,
        })
    }

    pub fn into_prepared(mut self) -> Option<Box<Prepared>> {
        if self.replacement.is_some() || self.collect_confirmed {
            return None;
        }
        let bytes = self.validated.take()?;
        // A partial paste must never replace the complete document.
        let (preset, recipe) = match self.partial.take() {
            Some(part) => (part.original, part.recipe),
            None => {
                self.rotation.restore(&mut self.preset, &mut self.recipe);
                (self.preset, self.recipe)
            }
        };
        Some(Box::new(Prepared {
            room: self.room,
            keep_links: self.keep_links,
            skipped_foreign_links: self.skipped_foreign_links,
            bytes,
            preset,
            recipe,
        }))
    }

    pub fn resume(&mut self, club: &mut Club) -> Result<(), String> {
        if !self.reusing {
            return Ok(());
        }
        self.refresh(club);
        self.preset.check_outside()?;
        self.reusing = true;
        // A warm paste usually reaches the preview in the click event itself.
        // Split large jobs across ticks to respect the Wasm instruction budget.
        if self.preset.furni.len() <= 200
            && self
                .validated
                .as_ref()
                .is_some_and(|b| b.len() <= 128 * 1024)
        {
            for _ in 0..3 {
                let stage = self.stage;
                if !matches!(stage, Stage::Inventory | Stage::Stock | Stage::Allocate) {
                    break;
                }
                self.step(club, &Default::default())?;
                if self.stage == stage || self.inventory.len() > 1024 {
                    break;
                }
            }
        }
        Ok(())
    }

    fn can_change_source(&self) -> bool {
        !self.placing()
            && !matches!(
                self.stage,
                Stage::Drop | Stage::Run | Stage::Return | Stage::End
            )
    }

    fn complete(&self) -> bool {
        self.stage == Stage::End
            && !self.whole.failed
            && self.finished
            && self.validated.is_some()
            && self.picking_up.is_none()
            && self
                .run
                .as_ref()
                .is_some_and(|r| !r.stopping && r.skipped == 0)
    }

    // Keep the original document, but never carry over the first run's IDs,
    // confirmations, helper, trigger staging, or position.
    fn again(&mut self, club: &mut Club) {
        if !self.complete() {
            return;
        }
        self.run = None;
        self.rules = Default::default();
        self.finished = false;
        self.estimated_usage = None;
        self.coords = Default::default();
        self.requested = None;
        self.reusing = true;
        if let Err(why) = self.resume(club) {
            self.message = why;
            self.end();
        }
    }

    // Position is a choice for this paste, never an edit to the saved
    // floorplan. Keep it through source changes and repeated previews.
    fn using_saved_position(&self) -> bool {
        self.preset.floorplan.is_some() && !self.whole.custom_position
    }

    pub fn targeting(&self) -> bool {
        (self.stage == Stage::Drop && self.dropping.is_none())
            || (self.in_preview()
                && self.trigger_review.is_none()
                && self.rules.draft.is_none()
                && (self.picker != Picking::None || self.adjust.active().is_some()))
    }

    pub fn in_preview(&self) -> bool {
        self.rules.draft.is_none()
            && !self.using_saved_position()
            && matches!(self.stage, Stage::Preview | Stage::Check | Stage::Ready)
    }

    // Keep confirmed work and the final pickup decision available across
    // long placements. Only the unconfirmed preview follows panel visibility.
    pub fn awaiting_replacement(&self) -> bool {
        self.replacement.is_some() && self.can_change_source()
    }

    pub fn placing(&self) -> bool {
        self.wall_restore.running()
            || self.floor_wait.is_some()
            || (self.stage == Stage::Check && self.using_saved_position())
            || matches!(
                self.stage,
                Stage::Run | Stage::PrepareSpare | Stage::Drop | Stage::Return
            )
    }

    pub fn needs_steps(&self) -> bool {
        if self.wall_restore.running() {
            return !self.wall_restore.paused();
        }
        if self.floor_wait.is_some() {
            return true;
        }
        match self.stage {
            Stage::End => self.collect_confirmed,
            Stage::Whole => false,
            Stage::Missing => self.awaiting_replacement(),
            Stage::Preview | Stage::Ready => self.picker != Picking::None || self.anchor.is_some(),
            Stage::Drop => self.dropping.is_some(),
            Stage::Run => self.run.as_ref().is_some_and(|run| {
                run.paused.is_none()
                    || (run.review(&self.recipe, &self.preset).is_none()
                        && (self.kit.busy() || (run.always_skip && run.skip_pending())))
            }),
            Stage::Reading
            | Stage::Plan
            | Stage::Prepare
            | Stage::Validate
            | Stage::Inventory
            | Stage::Stock
            | Stage::Club
            | Stage::Allocate
            | Stage::Partial
            | Stage::PrepareSpare
            | Stage::Check
            | Stage::Return => true,
        }
    }

    pub fn recolored(&mut self, id: i32, rgb: crate::colors::Rgb) {
        if let Some(run) = &mut self.run {
            run.colors.update(id, rgb);
        }
    }

    pub fn observe_loan(&mut self, loan: &crate::placement::LoanEvent) {
        self.kit.observe_loan(loan);
        if let Some(drop) = &mut self.dropping {
            drop.observe_loan(loan);
        }
        if let Some(run) = &mut self.run {
            run.observe_loan(loan);
        }
    }

    pub fn added(&mut self, f: &Furni) {
        self.floor.changed(f);
        self.ground.invalidate();
        self.kit.added(f);
        if let Some(drop) = &mut self.dropping {
            drop.added(f)
        }
        if let Some(run) = &mut self.run {
            run.added(f)
        }
    }
    pub fn moved(&mut self, f: &Furni) {
        self.floor.changed(f);
        self.ground.invalidate();
        if let Some(run) = &mut self.run {
            run.moved(f);
        }
    }
    pub fn arrived(&mut self, f: &OwnedFurni) {
        self.kit.arrived(f);
        if self.stock.recount(f) {
            return;
        }
        // An arrival between the inventory read and its indexing tick must
        // be deduplicated against that same batch, not counted twice.
        match self.stage {
            Stage::Stock => self.inventory.push(f.clone()),
            Stage::Inventory => {}
            _ => self.stock.arrived(f),
        }
    }

    pub fn inventory_reloaded(&mut self) {
        self.kit.owned_tiles = None;
        self.kit.discard_initial_stock();
        if self.stage != Stage::Inventory {
            self.rules.recheck = !self.rules.selected.is_empty();
        }
    }

    pub fn gone(&mut self, f: &OwnedFurni) {
        if !self.stock.recount(f) {
            if self.stage == Stage::Stock {
                self.inventory.retain(|v| v.id != f.id);
            }
            self.stock.gone(f);
        }
        if self.rules.selected.contains(&f.class.code) && !self.cart.items.is_empty() {
            self.rules.recheck = true;
        }
        self.kit.gone(f);
        if let Some(drop) = &mut self.dropping {
            drop.gone(f)
        }
        if let Some(run) = &mut self.run {
            run.gone(f)
        }
    }
    pub fn removed(&mut self, f: &Furni) {
        self.floor.removed(f.id);
        self.ground.invalidate();
        if let Some(run) = &mut self.run {
            let lost = run.lost_item();
            run.removed(f);
            if self.stage == Stage::Run
                && run.lost_item()
                && !lost
                && run.review(&self.recipe, &self.preset).is_some()
            {
                crate::EasyBuild::PANEL.open();
            }
        }
        if self.picking_up.is_some_and(|(id, _)| id == f.id) {
            self.picking_up = None
        }
    }
    pub fn receive(&mut self, p: &PacketIn) {
        if matches!(
            p.name,
            Incoming::HeightMap
                | Incoming::HeightMapUpdate
                | Incoming::Objects
                | Incoming::ObjectUpdate
        ) {
            self.ground.invalidate();
        }
        self.room_style.observe(p);
        self.floor_reply(p);
        if let Some(run) = &mut self.run {
            run.receive(p)
        }
    }

    pub fn tick(&mut self, club: &mut Club, style: Style, details: &crate::preset::Details) {
        if let Some(deadline) = self.floor_wait {
            self.wait_for_floor(deadline);
            return;
        }
        if self.settling() {
            return;
        }
        if self.stage == Stage::End {
            return;
        }
        let room = Room.info();
        // The client advances plugin timers before it reports RoomLeft.
        if room.is_none() && self.await_return(self.room) {
            return;
        }
        let Some(info) = room.filter(|r| r.id == self.room && allowed(r)) else {
            self.finished = false;
            club.cancel();
            self.message="Room or editing rights changed. Paste stopped. Check any placed items and stack tile.".into();
            self.end();
            return;
        };
        if self.in_preview() && self.replacement.is_none() {
            if Clock.open_for() >= self.expires && self.escape() {
                self.message =
                    "Preview expired. Pick a location or apply the coordinates again.".into();
            }
            self.track_handle();
        }
        if let Err(why) = self.step(club, details) {
            match self.stage {
                Stage::Check if self.using_saved_position() => {
                    self.message = why;
                    self.end();
                }
                Stage::Check => {
                    // Keep a failed pin as the keyboard cursor. The next
                    // arrow can cross a gap without jumping to the mouse.
                    let failed = self.anchor;
                    self.pick(Picking::Origin);
                    if self.replacement.is_none() {
                        self.anchor = failed;
                        self.picker = Picking::None;
                    }
                    self.message = why;
                }
                Stage::Run => {
                    let why = self.run.as_ref().map_or_else(
                        || why.clone(),
                        |run| {
                            crate::labels::describe(
                                &why,
                                run.active_code(&self.recipe, &self.preset),
                            )
                        },
                    );
                    let mut why = why;
                    if let Some(run) = &mut self.run {
                        run.paused = Some(why.clone());
                        let problem = run.problem(
                            &self.preset,
                            &self.recipe,
                            &self.cart,
                            self.options.source,
                        );
                        if let Some(issue) = problem
                            && let Some(action) = run.automatic(issue)
                        {
                            run.decide(issue, action, &self.preset, &self.recipe, &self.cart);
                            if run.paused.is_none() {
                                return;
                            }
                        }
                        if run.review(&self.recipe, &self.preset).is_none()
                            && run.always_skip
                            && run.skip(&self.preset, &self.recipe)
                        {
                            return;
                        }
                        if let Some(issue) = problem {
                            why = format!(
                                "{} · {}. {}",
                                issue.label(&self.preset),
                                issue.location(),
                                crate::labels::translated(run.paused.as_deref().unwrap_or(&why))
                            );
                            crate::EasyBuild::PANEL.open();
                        } else if run.review(&self.recipe, &self.preset).is_some() {
                            crate::EasyBuild::PANEL.open();
                        }
                    }
                    if self.replacement.is_some() {
                        Chat.notice(format!("Replace paused. {why}"));
                    } else {
                        Chat.notice(format!("Paste paused. {why}"));
                    }
                }
                Stage::Drop => {
                    if self.stopping_drop && !self.temporary {
                        self.message = "Paste stopped. Check the stack tile in the room.".into();
                        self.end();
                    } else if self.temporary {
                        self.finish(true);
                        self.message.push_str(&format!(" {why}"));
                    } else {
                        self.dropping = None;
                        self.message = why;
                    }
                }
                _ => {
                    club.cancel();
                    self.message = why;
                    self.end();
                }
            }
        } else if self.complete() {
            if self.run.as_ref().is_some_and(Run::switched) {
                // A manual fallback can change the number of permanent loans.
                club.forget_usage();
            } else if self.cart.club_count > 0 {
                club.finished_loans(self.estimated_usage);
            }
            if self.repeat && self.run.as_ref().is_none_or(|r| r.colors.ready()) {
                crate::EasyBuild::PANEL.open();
                self.again(club);
            }
        }
        // A replacement has a fixed target even before stock and floor checks
        // finish. Run after the transition, which can clear old paste ghosts.
        if self.replacement.is_some() {
            self.update_replacement(&info, style);
        } else if self.in_preview() {
            // Draw the newly checked position on this tick, even during
            // repeated key presses or continuous motion on an axis.
            self.update_ghosts(&info, style);
        }
    }

    fn step(&mut self, club: &mut Club, details: &crate::preset::Details) -> Result<(), String> {
        match self.stage {
            Stage::Reading => {
                let r = self.reader.as_mut().unwrap();
                if r.batch()? {
                    self.preset = std::mem::take(&mut r.preset);
                    self.skipped_foreign_links =
                        self.preset.filter_outside(self.room, self.keep_links);
                    if self.preset.furni.is_empty() && self.using_saved_position() {
                        self.whole_choices();
                    } else {
                        self.stage = Stage::Plan;
                    }
                }
            }
            Stage::Partial => self.prepare_partial()?,
            Stage::Plan => {
                self.plan = Some(plan::build(&self.preset)?);
                self.stage = Stage::Prepare;
            }
            Stage::Prepare => {
                self.recipe = Recipe::new(&mut self.preset, self.plan.take().unwrap())?;
                self.stage = Stage::Validate;
            }
            Stage::Validate => self.validate(club)?,
            Stage::Inventory => self.load_inventory(),
            Stage::Stock => self.check_stock(club),
            Stage::Club => self.check_club(club),
            Stage::Allocate => self.allocate(club)?,
            Stage::Check => {
                self.check()?;
                if self.stage == Stage::Ready
                    && self.direct
                    && self.replacement.is_some()
                    && self.options.source == Source::PreferClub
                {
                    self.cart.release_unused_loan(club);
                }
                if self.stage == Stage::Ready && self.using_saved_position() {
                    self.stage = Stage::Check;
                    self.auto_begin(club)?;
                }
            }
            Stage::PrepareSpare => self.prepare_first_spare(club)?,
            Stage::Drop if self.dropping.is_some() => self.drop_spare()?,
            Stage::Run => self.advance_run(details)?,
            Stage::Return => self.return_spares(),
            // These screens wait for a user action, not another timer tick.
            Stage::Missing
            | Stage::Preview
            | Stage::Whole
            | Stage::Ready
            | Stage::Drop
            | Stage::End => {}
        }
        Ok(())
    }
}

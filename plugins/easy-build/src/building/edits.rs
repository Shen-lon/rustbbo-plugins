//! Apply and verify one change at a time, keeping only the active request.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Value {
    State(i32),
    Height(i32),
    Paint(Color),
    Facing(Direction),
}

impl Value {
    fn read(self, f: &Furni) -> Result<Self, String> {
        Ok(match self {
            Self::State(_) => Self::State(f.state),
            Self::Height(_) => Self::Height((f.height * 100.).round() as i32),
            Self::Paint(_) => Self::Paint(f.color().ok_or("This item cannot be recolored.")?),
            Self::Facing(_) => Self::Facing(f.direction),
        })
    }

    fn set_snapshot(self, f: &mut Furni) {
        match self {
            Self::State(v) => f.state = v,
            Self::Height(v) => f.height = v as f32 / 100.,
            Self::Facing(v) => f.direction = v,
            Self::Paint(_) => {}
        }
    }

    fn validate(self, f: &Furni) -> Result<(), String> {
        match self {
            Self::Paint(c) => {
                let palette = f.palette();
                if !palette.contains(&c) {
                    return Err("Color unavailable. Copy a color from this type.".into());
                }
                if !f.color().is_some_and(|old| palette.contains(&old)) {
                    return Err("The original color cannot be restored.".into());
                }
            }
            Self::Facing(d) => {
                if !Wired.can_edit() {
                    return Err("Rotation needs WIRED editing rights.".into());
                }
                let shape = f.class.shape().ok_or("Unknown rotations for this item.")?;
                if !shape.directions.contains(&d) || !shape.directions.contains(&f.direction) {
                    return Err(format!("{} cannot face rotation {}.", name(f), d as u8));
                }
            }
            Self::State(_) if !inspect::available(STATE) => {
                return Err("WIRED state unavailable.".into());
            }
            Self::Height(_) if !inspect::available(Z) => {
                return Err("WIRED altitude unavailable.".into());
            }
            _ => {}
        }
        Ok(())
    }

    fn send(self, f: &Furni) -> Result<(), String> {
        self.validate(f)?;
        match self {
            Self::State(v) => f.set_wired_value(STATE, v),
            Self::Height(v) => f.set_wired_value(Z, v),
            Self::Paint(c) => f.recolor(c),
            Self::Facing(d) => {
                // WIRED rotation is the index in the class's supported directions.
                let side = f
                    .class
                    .shape()
                    .and_then(|shape| shape.directions.iter().position(|v| *v == d))
                    .ok_or("Unsupported rotation.")?;
                f.set_wired_value("-122", side as i32);
            }
        }
        Ok(())
    }
}

struct Applying {
    changes: Vec<(Value, Value)>,
    expected: Furni,
    done: usize,
    sent: Option<Duration>,
    stop: bool,
    failed: Option<Value>,
}
impl Applying {
    fn new(expected: Furni, changes: Vec<(Value, Value)>) -> Self {
        Self {
            expected,
            changes,
            done: 0,
            sent: None,
            stop: false,
            failed: None,
        }
    }
    fn tick(
        &mut self,
        room: i32,
        now: Duration,
        can_send: bool,
        details: &crate::preset::Details,
    ) -> Result<bool, String> {
        let f = self.expected.now().ok_or("The item left the room.")?;
        let info = Room
            .info()
            .filter(|r| r.id == room && r.can_build())
            .ok_or("Room or building rights changed.")?;
        if f.id != self.expected.id
            || f.owner_id != self.expected.owner_id
            || f.class.code != self.expected.class.code
            || f.tile != self.expected.tile
            || Me.about().is_none_or(|me| {
                f.owner_id != me.id && !(info.is_mine() && placement::club_id(f.id.number))
            })
        {
            return Err("Use your own items or BC items in your room.".into());
        }
        // An update can revoke use while an edit is queued or in flight.
        // Leave the other properties and the user's Force state toggle alone.
        if crate::details::live_state(&f, details).is_none()
            && let Some(offset) = self.changes[self.done..]
                .iter()
                .position(|(_, to)| matches!(to, Value::State(_)))
        {
            self.changes.remove(self.done + offset);
            if offset == 0 {
                self.sent = None;
                if self.done == self.changes.len() {
                    return Ok(true);
                }
            }
        }
        if let Some(sent) = self.sent {
            let (_, to) = self.changes[self.done];
            if to.read(&f).inspect_err(|_| self.failed = Some(to))? != to {
                let timeout = if matches!(to, Value::State(_)) {
                    Duration::from_millis(500)
                } else {
                    TIMEOUT
                };
                if now.saturating_sub(sent) >= timeout {
                    self.failed = Some(to);
                    return Err("No confirmation. Check the item in the room.".into());
                }
                return Ok(false);
            }
            to.set_snapshot(&mut self.expected);
            self.sent = None;
            self.done += 1;
            if self.done == self.changes.len() {
                return Ok(true);
            }
        }
        if self.stop {
            return Err("Stopped after the last confirmed change.".into());
        }
        if !can_send {
            return Ok(false);
        }
        let (from, to) = self.changes[self.done];
        if !crate::mover::same_except_state(&self.expected, &f)
            || from.read(&f).inspect_err(|_| self.failed = Some(to))? != from
        {
            return Err("Item changed during this edit.".into());
        }
        if let Err(why) = to.send(&f) {
            self.failed = Some(to);
            return Err(why);
        }
        self.sent = Some(now);
        Ok(false)
    }
}

#[derive(Default)]
pub(super) struct Engine {
    current: Option<Applying>,
    last_write: Option<Duration>,
}

impl Tool {
    pub(crate) fn busy(&self) -> bool {
        self.engine.current.is_some() || !self.queue.is_empty() || !self.drops.is_empty()
    }
    pub(super) fn stop_edit(&mut self) {
        if let Some(task) = self.engine.current.as_mut() {
            task.stop = true;
        }
    }
    fn disable(&mut self, failed: Value) {
        match failed {
            Value::State(_) => self.force_state = false,
            Value::Height(_) => self.force_height = false,
            Value::Paint(_) => self.force_color = false,
            Value::Facing(_) => self.force_rotation = false,
        }
        let keep = |v: &Value| std::mem::discriminant(v) != std::mem::discriminant(&failed);
        self.queue.retain_mut(|r| {
            r.values.retain(keep);
            !r.values.is_empty()
        });
        self.drops.retain_mut(|r| {
            r.values.retain(keep);
            !r.values.is_empty()
        });
    }

    fn begin(&mut self, req: Request, details: &crate::preset::Details) {
        let mut changes = Vec::new();
        self.status.clear();
        for desired in req.values {
            let Ok(from) = desired.read(&req.item) else {
                self.disable(desired);
                continue;
            };
            if desired == from {
                continue;
            }
            if let Value::State(wanted) = desired {
                if wanted < 0 || crate::details::live_state(&req.item, details).is_none() {
                    continue;
                }
                // Loaded animation IDs can be sparse. An empty list, or one
                // missing the item's current state, isn't authoritative.
                let states = req.item.class.states();
                if states.contains(&req.item.state) && !states.contains(&wanted) {
                    self.disable(desired);
                    continue;
                }
            }
            changes.push((from, desired));
        }
        if !changes.is_empty() {
            self.engine.current = Some(Applying::new(req.item, changes));
        }
    }
    pub(crate) fn tick(&mut self, now: Duration, step_ms: u16, details: &crate::preset::Details) {
        if self.seen.is_some() && !self.live(now) {
            self.disarm();
        }
        self.drops.retain(|d| now.saturating_sub(d.at) < TIMEOUT);
        let can_send = self.engine.last_write.is_none_or(|t| {
            now.saturating_sub(t) >= Duration::from_millis(step_ms.clamp(100, 1000).into())
        });
        if self.engine.current.is_none()
            && can_send
            && let Some(req) = self.queue.pop_front()
        {
            self.begin(req, details);
        }
        let Some(task) = self.engine.current.as_mut() else {
            return;
        };
        let room = self.room.unwrap_or_default();
        let result = task.tick(room, now, can_send, details);
        if matches!(result, Ok(false)) {
            if task.sent == Some(now) {
                self.engine.last_write = Some(now);
            }
            return;
        }
        let mut task = self.engine.current.take().unwrap();
        if let Some(failed) = task.failed.take()
            && !task.stop
        {
            self.disable(failed);
            self.status.clear();
            task.sent = None;
            task.changes.remove(task.done);
            if task.done < task.changes.len() {
                self.engine.current = Some(task);
            }
            return;
        }
        let error = result.err();
        if error.is_some() {
            self.disarm();
        }
        self.status = error.unwrap_or_else(|| format!("{} updated.", name(&task.expected)));
    }
}

//! Split large jobs across Rustbbo callbacks. A partial plan is never
//! displayed or executed. Each confirmation starts with a new room read.
use super::*;

pub(super) const PER_TICK: usize = 1_000;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Purpose {
    Preview,
    Confirm,
    Natural,
    Helper,
}

enum Phase {
    Read,
    Prepare(Vec<Furni>),
    Plan(Box<plan::Builder>),
    Finish(Plan),
}

pub(super) struct Work {
    purpose: Purpose,
    phase: Phase,
    offset: Offset,
}

impl Mover {
    pub(super) fn queue_large(&mut self, purpose: Purpose) -> bool {
        if self.selected.len() <= PER_TICK {
            return false;
        }
        self.dirty = false;
        self.next_ghost = None;
        self.large = Some(Box::new(Work {
            purpose,
            phase: Phase::Read,
            offset: self.offset,
        }));
        true
    }

    pub(super) fn advance_large(&mut self, work: Work) {
        if self.stopping {
            return;
        }
        let purpose = work.purpose;
        let result = if self.dirty || self.offset != work.offset {
            Err("The room changed. Review the new preview first.".into())
        } else {
            self.step_large(work)
        };
        if let Err(why) = result {
            if purpose == Purpose::Helper {
                self.finish_move(why);
            } else {
                self.update_preview(Err(why));
            }
        }
    }

    fn step_large(&mut self, work: Work) -> Result<(), String> {
        let info = self.checked_room()?;
        let purpose = work.purpose;
        let phase = match work.phase {
            Phase::Read => {
                let all = Furniture.all();
                self.validate_items(&all)?;
                Phase::Prepare(all)
            }
            Phase::Prepare(all) => {
                let mut offset = work.offset;
                if purpose == Purpose::Natural {
                    offset.stack = false;
                }
                Phase::Plan(Box::new(plan::Builder::new(
                    &self.selected,
                    &all,
                    offset,
                    &self.terrain,
                    info.door,
                    None,
                )?))
            }
            Phase::Plan(mut builder) => {
                let helper = self
                    .helper
                    .as_ref()
                    .filter(|_| self.offset.stack && self.temporary.is_none());
                if builder.advance(&self.selected, helper, None, PER_TICK)? {
                    Phase::Finish(builder.result)
                } else {
                    Phase::Plan(builder)
                }
            }
            Phase::Finish(plan) => {
                match purpose {
                    Purpose::Preview => self.update_preview(Ok(plan)),
                    Purpose::Helper => {
                        if plan != self.plan {
                            return Err("Move cancelled. The room or stack tile changed the preview. Check the selection and tile size.".into());
                        }
                        self.begin_with_helper();
                    }
                    Purpose::Confirm if plan != self.plan => {
                        self.update_preview(Ok(plan));
                        self.message = "The room changed. Review the new preview first.".into();
                    }
                    Purpose::Confirm
                        if self.automatic
                            && self.offset.stack
                            && self.helper.is_none()
                            && plan.blocked.is_empty() =>
                    {
                        self.queue_large(Purpose::Natural);
                    }
                    Purpose::Confirm => self.start_confirmed(),
                    Purpose::Natural => {
                        if plan == self.plan {
                            self.offset.stack = false;
                        }
                        self.start_confirmed();
                    }
                }
                return Ok(());
            }
        };
        self.large = Some(Box::new(Work { phase, ..work }));
        Ok(())
    }
}

//! Native BC placement requests and warnings. Never confirm a prompt ourselves.
use super::*;

pub(crate) const BC_WAIT: Duration = Duration::from_secs(5);
const PROMPT_WAIT: Duration = Duration::from_secs(45);

#[derive(Clone, Copy, PartialEq)]
enum Event {
    Request,
    Warning,
    Confirmed,
}

pub(crate) struct LoanEvent {
    at: Tile,
    facing: i32,
    offer: i32,
    event: Event,
}

impl LoanEvent {
    pub fn incoming(packet: &PacketIn) -> Option<Self> {
        if packet.name != Incoming::BuildersClubPlacementWarning {
            return None;
        }
        let (0, _, offer, _, x, y, facing) =
            packet.read::<(i32, i32, i32, String, i32, i32, i32)>()?
        else {
            return None;
        };
        Some(Self {
            at: (x, y).into(),
            facing,
            offer,
            event: Event::Warning,
        })
    }

    pub fn outgoing(packet: &PacketOut) -> Option<Self> {
        if packet.name != Outgoing::BuildersClubPlaceRoomItem {
            return None;
        }
        let (_, offer, _, x, y, facing, confirmed) =
            packet.read::<(i32, i32, String, i32, i32, i32, bool)>()?;
        Some(Self {
            at: (x, y).into(),
            facing,
            offer,
            event: if confirmed {
                Event::Confirmed
            } else {
                Event::Request
            },
        })
    }
}

#[derive(Debug, Clone, Default)]
pub(crate) struct Loan {
    offer: Option<i32>,
    warned: bool,
    pub prompt: bool,
    until: Option<Duration>,
}

impl Loan {
    pub fn observe(&mut self, signal: &LoanEvent, at: Tile, facing: Direction) {
        if signal.at != at
            || signal.facing != facing as i32
            || self.offer.is_some_and(|id| id != signal.offer)
        {
            return;
        }
        self.offer = Some(signal.offer);
        match signal.event {
            Event::Warning if !self.warned => {
                self.prompt = true;
                self.warned = true;
                self.until = Some(Clock.open_for() + PROMPT_WAIT);
            }
            Event::Confirmed if self.prompt => {
                self.prompt = false;
                self.until = Some(Clock.open_for() + BC_WAIT);
            }
            _ => {}
        }
    }

    pub fn deadline(&self, ordinary: Duration) -> Duration {
        ordinary.max(self.until.unwrap_or_default())
    }
}

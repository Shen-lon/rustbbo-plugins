//! Move and Paste share source policy. Callers own the screens and timers.
use super::*;

pub enum Catalog {
    Waiting,
    Ready,
    Fallback(String),
}

impl Source {
    pub fn inventory(
        self,
        since: Duration,
        now: Duration,
    ) -> Result<Option<Vec<OwnedFurni>>, &'static str> {
        if self == Self::Club {
            return Ok(Some(Vec::new()));
        }
        if Inventory.is_loaded(Belongings::Furni) {
            return Ok(Some(Inventory.furni()));
        }
        if now.saturating_sub(since) >= Duration::from_secs(30) {
            return Err("Inventory did not load.");
        }
        Ok(None)
    }

    pub fn poll_catalog(self, club: &mut Club, now: Duration) -> Result<Catalog, String> {
        match club.step(now) {
            Ok(false) => Ok(Catalog::Waiting),
            Ok(true) => Ok(Catalog::Ready),
            Err(why) if self != Self::Club => {
                club.keep_matches();
                Ok(Catalog::Fallback(why))
            }
            Err(why) => Err(why),
        }
    }
}

impl Stock {
    /// Return true only if a scan needs further ticks. An explicit refresh
    /// bypasses the in-memory reuse path, as does a changed request.
    pub fn begin_catalog(&self, options: Options, club: &mut Club, reuse: bool) -> bool {
        if options.source == Source::Owned {
            return false;
        }
        let wanted = self.wanted_with_tools(options);
        if wanted.is_empty() || (reuse && club.reuse(&wanted)) {
            return false;
        }
        club.begin(wanted);
        true
    }
}

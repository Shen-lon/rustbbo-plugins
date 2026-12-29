//! One estimate per job. Sample the active phase's real progress, including
//! server latency. Drop the sample on pause, restart or a different phase.
use plugins::prelude::*;

#[derive(Default)]
pub(crate) struct Eta {
    sample: Option<(&'static str, usize, usize, Duration)>,
}

impl Eta {
    fn remaining(
        &mut self,
        phase: &'static str,
        done: usize,
        total: usize,
        now: Duration,
    ) -> Option<u64> {
        if done >= total {
            self.sample = None;
            return Some(0);
        }
        let (old, n, start, since) = *self.sample.get_or_insert((phase, total, done, now));
        if old != phase || n != total || done < start || now < since {
            self.sample = Some((phase, total, done, now));
            return None;
        }
        let elapsed = now.saturating_sub(since);
        if done == start || elapsed.is_zero() {
            return None;
        }
        Some((elapsed.as_secs_f64() * (total - done) as f64 / (done - start) as f64).ceil() as u64)
    }
}

pub(crate) struct Progress {
    done: usize,
    total: usize,
}

impl Progress {
    pub fn new(done: usize, total: usize) -> Self {
        Self {
            done: done.min(total),
            total,
        }
    }

    pub fn show(&self, ui: &mut Ui, label: &'static str, eta: &mut Eta, paused: bool) {
        let left = self.total - self.done;
        self.bar(
            ui,
            label,
            &format!("{label}  {} / {}  ({left} left)", self.done, self.total),
            eta,
            paused,
        );
    }

    pub fn status(&self, ui: &mut Ui, message: &'static str, eta: &mut Eta, paused: bool) {
        self.bar(ui, message, message, eta, paused);
    }

    fn bar(&self, ui: &mut Ui, phase: &'static str, message: &str, eta: &mut Eta, paused: bool) {
        if self.total == 0 {
            return;
        }
        let seconds = if paused {
            eta.sample = None;
            None
        } else {
            eta.remaining(phase, self.done, self.total, Clock.open_for())
        };
        let time = seconds.map_or_else(
            || "--:--".into(),
            |s| format!("{:02}:{:02}", s / 60, s % 60),
        );
        ui.progress(
            format!("{message}  ·  ETA {time}"),
            self.done as f32 / self.total as f32,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn estimate_uses_real_throughput_and_restarts_at_phase_boundaries() {
        let mut eta = Eta::default();
        let seconds = Duration::from_secs;
        assert_eq!(eta.remaining("Move", 0, 200, seconds(0)), None);
        assert_eq!(eta.remaining("Move", 10, 200, seconds(5)), Some(95));
        assert_eq!(eta.remaining("Move", 200, 200, seconds(60)), Some(0));
        assert_eq!(eta.remaining("Copy", 50, 200, seconds(90)), None);
        assert_eq!(eta.remaining("Copy", 100, 200, seconds(93)), Some(6));
        assert_eq!(eta.remaining("Setup", 100, 200, seconds(94)), None);
        assert_eq!(eta.remaining("Setup", 100, 250, seconds(97)), None);
    }
}

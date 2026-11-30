//! When the source hears about the playback, as the web player tells Jellyfin (app/src/screens/Player.tsx): a start once the picture
//! runs, the position every 10 s while it plays or is paused, one more right after a pause or a jump, and one stop at the end, only for a
//! play that started. The calls themselves go through `Sources::report`, on the player's threads.

use super::source::Report;

pub const EVERY_MS: u32 = 10_000;

#[derive(Default, Debug)]
pub struct Reports {
    started: bool,
    stopped: bool,
    last: u32,
}

impl Reports {
    pub fn new() -> Reports {
        Reports::default()
    }

    pub fn started(&self) -> bool {
        self.started
    }

    /// once a frame; `running`: the pipeline has given its first time and has not ended
    pub fn tick(&mut self, now: u32, running: bool) -> Option<Report> {
        if self.stopped || !running {
            return None;
        }
        if !self.started {
            self.started = true;
            self.last = now;
            return Some(Report::Start);
        }
        if now.wrapping_sub(self.last) >= EVERY_MS {
            self.last = now;
            return Some(Report::Progress);
        }
        None
    }

    /// a pause, a play again, a jump that landed: the position now
    pub fn poke(&mut self, now: u32) -> Option<Report> {
        if !self.started || self.stopped {
            return None;
        }
        self.last = now;
        Some(Report::Progress)
    }

    /// the player closes or moves on: one stop, for a play that started
    pub fn stop(&mut self) -> Option<Report> {
        if !self.started || self.stopped {
            return None;
        }
        self.stopped = true;
        Some(Report::Stop)
    }

    pub fn wait_ms(&self, now: u32) -> Option<u32> {
        (self.started && !self.stopped).then(|| EVERY_MS.saturating_sub(now.wrapping_sub(self.last)).max(1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_start_once_it_runs_then_every_ten_seconds_and_one_stop() {
        let mut r = Reports::new();
        assert_eq!(r.tick(0, false), None);
        assert_eq!(r.stop(), None, "no stop for a play that never started");
        assert_eq!(r.tick(1000, true), Some(Report::Start));
        assert_eq!(r.tick(1000 + EVERY_MS - 1, true), None);
        assert_eq!(r.tick(1000 + EVERY_MS, true), Some(Report::Progress));
        assert_eq!(r.poke(15_000), Some(Report::Progress));
        assert_eq!(r.tick(15_000 + EVERY_MS - 1, true), None, "a pause or a jump starts the ten seconds again");
        assert_eq!(r.stop(), Some(Report::Stop));
        assert_eq!(r.stop(), None);
        assert_eq!(r.tick(99_000, true), None);
        assert_eq!(r.poke(99_000), None);
    }

    #[test]
    fn a_play_that_never_started_hears_nothing() {
        let mut r = Reports::new();
        assert_eq!(r.poke(500), None);
        assert_eq!(r.wait_ms(500), None);
    }
}

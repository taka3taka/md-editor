//! When something last happened in a terminal: Enter was pressed, or its
//! program worked. Not when it only drew itself again.

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Output this soon after a key, a click or a new size is the answer to that.
const ECHO: Duration = Duration::from_secs(2);
/// Output that goes on for this long is work.
const WORK: Duration = Duration::from_millis(1500);
/// A longer pause ends it.
const PAUSE: Duration = Duration::from_secs(1);
/// An agent shows the conversation it goes on with, which is not new.
const STARTING: Duration = Duration::from_secs(30);

pub struct LastUsed {
    /// Milliseconds since 1970, or 0 when it is not known.
    at: u64,
    opened: Instant,
    used: bool,
    quiet_until: Instant,
    /// The beginning and the latest piece of the output that goes on.
    output: Option<(Instant, Instant)>,
}

pub fn milliseconds(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH).map_or(0, |time| time.as_millis() as u64)
}

impl LastUsed {
    pub fn new(at: u64, now: Instant) -> Self {
        Self { at, opened: now, used: false, quiet_until: now, output: None }
    }

    pub fn at(&self) -> u64 {
        self.at
    }

    pub fn on_input(&mut self, data: &[u8], now: Instant, clock: SystemTime) {
        if data.contains(&b'\r') {
            (self.at, self.used) = (milliseconds(clock), true);
        } else {
            self.on_resize(now);
        }
    }

    pub fn on_resize(&mut self, now: Instant) {
        self.quiet_until = now + ECHO;
    }

    pub fn on_output(&mut self, now: Instant, clock: SystemTime) {
        if now < self.quiet_until || (!self.used && now.duration_since(self.opened) < STARTING) {
            self.output = None;
            return;
        }
        let begin = self.output.filter(|(_, last)| now.duration_since(*last) < PAUSE).map_or(now, |(begin, _)| begin);
        self.output = Some((begin, now));
        if now.duration_since(begin) >= WORK {
            self.at = milliseconds(clock);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tells_use_from_drawing_again() {
        let start = Instant::now();
        let at = |ms: u64| (start + Duration::from_millis(ms), UNIX_EPOCH + Duration::from_millis(1_000_000 + ms));
        let mut last = LastUsed::new(5, start);
        let work = |last: &mut LastUsed, from: u64, to: u64| (from..to).step_by(100).for_each(|ms| last.on_output(at(ms).0, at(ms).1));
        // The conversation of before is shown
        work(&mut last, 0, 10_000);
        assert_eq!(last.at(), 5);
        // A piece of output now and then
        for ms in [40_000, 45_000, 50_000] {
            work(&mut last, ms, ms + 300);
        }
        assert_eq!(last.at(), 5);
        // Another size, keys and clicks
        last.on_resize(at(60_000).0);
        work(&mut last, 60_000, 61_900);
        last.on_input(b"abc", at(62_000).0, at(62_000).1);
        work(&mut last, 62_000, 63_900);
        assert_eq!(last.at(), 5);
        // It works by itself
        work(&mut last, 70_000, 75_000);
        assert_eq!(last.at(), 1_074_900);
        last.on_input(b"\r", at(80_000).0, at(80_000).1);
        assert_eq!(last.at(), 1_080_000);
        // Enter soon after the start counts, and what follows it
        let mut last = LastUsed::new(0, start);
        last.on_input(b"\r", at(1000).0, at(1000).1);
        work(&mut last, 1100, 4100);
        assert_eq!(last.at(), 1_004_000);
    }
}

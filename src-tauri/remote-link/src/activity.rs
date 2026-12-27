//! Tells from the output whether a program is working, like `terminalActivity.ts`
//! does for the list in the editor. Done here as well, because the page stands
//! still while its window is hidden.

use std::time::{Duration, Instant};

pub const TICK: Duration = Duration::from_millis(500);
/// Output this soon after a key or a resize is its echo rather than work.
const ECHO: Duration = Duration::from_millis(700);
/// Ticks looked back on.
const TICKS: usize = 4;

#[derive(Default)]
pub struct Meter {
    recent: Vec<bool>,
    output: bool,
    last_input: Option<Instant>,
    busy: bool,
}

impl Meter {
    pub fn on_output(&mut self) {
        self.output = true;
    }

    pub fn on_input(&mut self, now: Instant) {
        self.last_input = Some(now);
    }

    pub fn last_input(&self) -> Option<Instant> {
        self.last_input
    }

    pub fn tick(&mut self, now: Instant) -> bool {
        let output = std::mem::take(&mut self.output);
        // Nothing can be told while the user types, so leave it as it was
        if self.last_input.is_some_and(|at| now.duration_since(at) < ECHO) {
            return self.busy;
        }
        self.recent.push(output);
        if self.recent.len() > TICKS {
            self.recent.remove(0);
        }
        let active = self.recent.iter().filter(|output| **output).count();
        self.busy = if self.busy { active > 0 } else { active >= TICKS - 1 };
        self.busy
    }
}

fn is_circle(c: char) -> bool {
    matches!(c, '◐' | '◓' | '◑' | '◒' | '\u{2800}'..='\u{28ff}')
}

/// What Claude Code tells with the first character of the title.
pub fn busy_from_title(title: &str) -> Option<bool> {
    match title.chars().next()? {
        '✳' => Some(false),
        c if is_circle(c) => Some(true),
        _ => None,
    }
}

/// The name of the conversation in the title of an agent, empty as long as it has none.
pub fn name_from_title(title: &str) -> &str {
    let text = title.trim_start_matches(|c| c == '✳' || is_circle(c)).trim();
    let is_id = |word: &str| word.len() > 23 && word.chars().all(|c| c.is_ascii_hexdigit() || c == '-') && word.matches('-').count() >= 4;
    let text = match text.split_once(" | ") {
        Some((first, rest)) if is_id(first.trim_end_matches("...")) => rest.trim(),
        _ => text,
    };
    if text == "Claude Code" || is_id(text.trim_end_matches("...")) { "" } else { text }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn needs_output_for_a_while_and_ends_after_silence() {
        let mut meter = Meter::default();
        let start = Instant::now();
        let mut tick = |n: u32, output: bool| {
            if output {
                meter.on_output();
            }
            meter.tick(start + TICK * n)
        };
        assert_eq!([true, true, true, false, false, false, false].map({
            let mut n = 0;
            move |output| {
                n += 1;
                tick(n, output)
            }
        }), [false, false, true, true, true, true, false]);
    }

    #[test]
    fn typing_is_not_work() {
        let mut meter = Meter::default();
        let start = Instant::now();
        for n in 0..10 {
            let now = start + TICK * n;
            meter.on_input(now);
            meter.on_output();
            assert!(!meter.tick(now));
        }
    }

    #[test]
    fn reads_titles() {
        assert_eq!(["✳ a", "◐ a", "⠋ a", "a", ""].map(busy_from_title), [Some(false), Some(true), Some(true), None, None]);
        assert_eq!(name_from_title("✳ Claude Code"), "");
        assert_eq!(name_from_title("◐ 題名 | 続き"), "題名 | 続き");
        assert_eq!(name_from_title("⠋ 01234567-89ab-cdef-0123-456789... | 題名"), "題名");
        assert_eq!(name_from_title("01234567-89ab-cdef-0123-456789abcdef"), "");
    }
}

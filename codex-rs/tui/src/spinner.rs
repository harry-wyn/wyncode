//! Spinner glyphs, accent colours and cycling verbs for the live status row.

use std::time::Duration;

use ratatui::style::Color;

use crate::terminal_palette::best_color;

pub(crate) const ACCENT: (u8, u8, u8) = (215, 119, 87);
pub(crate) const ACCENT_BRIGHT: (u8, u8, u8) = (235, 159, 127);
pub(crate) const RULE: (u8, u8, u8) = (136, 136, 136);

const GLYPHS: [&str; 6] = ["·", "✢", "*", "✶", "✻", "✽"];
const GLYPH_MS: u128 = 120;
const WORD_SECS: u64 = 7;

const WORDS: [&str; 40] = [
    "Flabbergasting",
    "Concocting",
    "Tinkering",
    "Rummaging",
    "Pondering",
    "Scheming",
    "Untangling",
    "Whittling",
    "Fettling",
    "Noodling",
    "Sleuthing",
    "Unravelling",
    "Conjuring",
    "Brewing",
    "Mulling",
    "Assembling",
    "Sifting",
    "Plotting",
    "Rewiring",
    "Polishing",
    "Hatching",
    "Juggling",
    "Kneading",
    "Marinating",
    "Puzzling",
    "Reticulating",
    "Simmering",
    "Stitching",
    "Tuning",
    "Weaving",
    "Bamboozling",
    "Cogitating",
    "Discombobulating",
    "Hornswoggling",
    "Lollygagging",
    "Moseying",
    "Perambulating",
    "Skedaddling",
    "Spelunking",
    "Wrangling",
];

pub(crate) fn accent() -> Color {
    best_color(ACCENT)
}

pub(crate) fn rule_color() -> Color {
    best_color(RULE)
}

/// Bounce through the glyphs so the star grows and then shrinks.
pub(crate) fn glyph(elapsed: Duration) -> &'static str {
    let last = GLYPHS.len() - 1;
    let step = (elapsed.as_millis() / GLYPH_MS) as usize % (last * 2);
    GLYPHS[if step <= last { step } else { last * 2 - step }]
}

pub(crate) fn word(seed: usize, elapsed: Duration) -> &'static str {
    WORDS[seed.wrapping_add((elapsed.as_secs() / WORD_SECS) as usize) % WORDS.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glyph_bounces_without_repeating_ends() {
        let at = |step: u64| glyph(Duration::from_millis(step * GLYPH_MS as u64));
        assert_eq!(at(0), "·");
        assert_eq!(at(5), "✽");
        assert_eq!(at(6), "✻");
        assert_eq!(at(10), "·");
    }

    #[test]
    fn word_changes_after_interval_and_seed_wraps() {
        let first = word(usize::MAX, Duration::ZERO);
        assert_ne!(first, word(usize::MAX, Duration::from_secs(WORD_SECS)));
        assert_eq!(first, word(usize::MAX, Duration::from_secs(WORD_SECS - 1)));
    }
}

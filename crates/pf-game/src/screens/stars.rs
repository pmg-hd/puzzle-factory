//! The three stars of a level. Each has its own sign, so that one can see
//! which of them is missing.

use crate::i18n::{t, tf};
use crate::save::Achieved;
use glam::vec2;
use pf_scene::Color;
use pf_ui::{Icon, Rect, TextStyle, Ui, segment};

/// One of the stars: whether it was earned is asked with [`got`].
pub struct Star {
    pub full: Icon,
    pub outline: Icon,
    /// Translation key of what it is for.
    pub key: &'static str,
}

pub const STARS: [Star; 3] = [
    Star {
        full: Icon::StarSolved,
        outline: Icon::StarSolvedOutline,
        key: "result.solved",
    },
    Star {
        full: Icon::StarFrugal,
        outline: Icon::StarFrugalOutline,
        key: "result.frugal",
    },
    Star {
        full: Icon::StarUnaided,
        outline: Icon::StarUnaidedOutline,
        key: "result.unaided",
    },
];

/// Which of [`STARS`] were earned.
pub fn got(achieved: Achieved) -> [bool; 3] {
    [achieved.solved, achieved.frugal, achieved.unaided]
}

/// Seconds from one star to the next in a result.
pub const STEP: f32 = 0.35;

/// The stars of a result, one after the other. `time` counts from the first.
pub fn result(ui: &mut Ui, area: Rect, earned: Achieved, time: f32) {
    let size = area.h.min(area.w / 3.6);
    let row = area.center_fit(vec2(3.0 * size + 2.0 * 0.12 * size, size));
    let cells = row.columns(3, 0.12 * size);
    for (index, ((cell, star), got)) in cells.zip(&STARS).zip(got(earned)).enumerate() {
        let shown = segment(time, STEP * index as f32, STEP);
        let shown = if got { shown } else { 0.0 };
        ui.star(cell, shown, star.full, star.outline);
    }
}

/// Width of a badge with stars of a size.
pub fn badge_width(size: f32) -> f32 {
    3.0 * size + 8.0
}

/// The stars of a level on a dark badge, to be drawn on its picture.
pub fn badge(ui: &mut Ui, area: Rect, achieved: Achieved) {
    ui.paint
        .rect(area, area.h * 0.5, Color::hex(0x0b0c0e).alpha(0.78));
    ui.paint
        .border(area, area.h * 0.5, 1.0, Color::WHITE.alpha(0.10));
    let cells = area.inset_xy(4.0, 0.0).columns(3, 0.0);
    let (light, dark) = (ui.theme.accent_light, ui.theme.accent_dark);
    let gold = light.mix(dark, 0.15);
    for ((cell, star), got) in cells.zip(&STARS).zip(got(achieved)) {
        // A level that was not solved yet does not blame anybody.
        let missing = if achieved.solved { 0.72 } else { 0.38 };
        let (icon, color) = if got {
            (star.full, gold)
        } else {
            (star.outline, Color::WHITE.alpha(missing))
        };
        ui.paint.icon(icon, cell, cell.w * 0.96, color);
    }
}

/// Tells what the stars that a level still has to give are for.
pub fn missing(achieved: Achieved) -> Option<String> {
    let left = STARS.iter().zip(got(achieved));
    let names: Vec<&str> = left
        .filter(|(_, got)| !got)
        .map(|(s, _)| t(s.key))
        .collect();
    let key = match names.len() {
        0 => return None,
        1 => "levels.missing",
        _ => "levels.missing_many",
    };
    Some(tf(key, &[("stars", &names.join(" · "))]))
}

/// Measures of the explanation: text, icon, and the gaps after the icon and
/// after the text.
fn legend_parts(ui: &mut Ui) -> (TextStyle, f32, f32, f32) {
    let compact = ui.is_compact();
    let style = TextStyle::new(if compact { 12.0 } else { 14.0 }).color(ui.theme.text_dim);
    let (icon, gap) = (if compact { 17.0 } else { 20.0 }, 5.0);
    let apart = if compact { 13.0 } else { 20.0 };
    (style, icon, gap, apart)
}

pub fn legend_width(ui: &mut Ui) -> f32 {
    let (style, icon, gap, apart) = legend_parts(ui);
    let texts = STARS.map(|star| ui.measure(t(star.key), &style, f32::MAX).x + 1.0);
    texts.iter().sum::<f32>() + 3.0 * (icon + gap) + 2.0 * apart
}

/// Explains the signs in one line that ends at the right edge of `area`.
pub fn legend(ui: &mut Ui, area: Rect) {
    let whole = legend_width(ui);
    let (style, icon, gap, apart) = legend_parts(ui);
    let widths = STARS.map(|star| ui.measure(t(star.key), &style, f32::MAX).x + 1.0);
    let gold = ui.theme.accent.alpha(0.9);
    let mut row = area;
    let mut row = row.cut_right(whole);
    for (star, width) in STARS.iter().zip(widths) {
        ui.paint.icon(star.full, row.cut_left(icon), icon, gold);
        row.cut_left(gap);
        ui.label(row.cut_left(width), t(star.key), style);
        row.cut_left(apart);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_stars_are_named() {
        let mut achieved = Achieved {
            solved: true,
            frugal: true,
            unaided: true,
        };
        assert_eq!(missing(achieved), None);
        achieved.unaided = false;
        assert!(missing(achieved).unwrap().ends_with(t("result.unaided")));
        let all = missing(Achieved::default()).unwrap();
        assert!(STARS.iter().all(|star| all.contains(t(star.key))));
    }
}

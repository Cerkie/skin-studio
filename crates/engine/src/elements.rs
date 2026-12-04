//! What the osu!standard skin elements are: their file names, how the game draws them (centered or not, tinted by the combo color,
//! animated), and what it shows when a skin leaves one out. One table, used by the skin editor (missing elements, trimming, frames of
//! an animation) and by the element creator (its templates).
use crate::create::ElementKind;

/// How the frames of an animated element are named.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Frames {
    None,
    /// `name-0`, `name-1`, ...
    Dash,
    /// `name0`, `name1`, ... (`sliderb`)
    Plain,
}

#[derive(Clone, Copy, Debug)]
pub struct Element {
    /// The file name without `@2x` and `.png` (and without the frame number of an animation).
    pub name: &'static str,
    pub label: &'static str,
    pub group: &'static str,
    /// Drawn with its middle on the point it belongs to: an uneven trim moves it on screen.
    pub centered: bool,
    /// Multiplied by the combo color in game.
    pub tinted: bool,
    pub frames: Frames,
    /// What the game does when the skin has none of it.
    pub missing: &'static str,
    /// Not needed when the skin has this one instead (the two spinner styles).
    pub instead_of: Option<&'static str>,
    /// The element creator's template for it.
    pub template: Option<ElementKind>,
}

#[allow(clippy::too_many_arguments)]
const fn el(name: &'static str, label: &'static str, group: &'static str, centered: bool, tinted: bool, frames: Frames, missing: &'static str, template: Option<ElementKind>) -> Element {
    Element { name, label, group, centered, tinted, frames, missing, instead_of: None, template }
}

const DEFAULT: &str = "The default skin's is used.";
const NONE_DRAWN: &str = "Nothing is drawn.";

use ElementKind as K;
use Frames::{Dash, None as Still, Plain};

pub const STANDARD: &[Element] = &[
    el("hitcircle", "Hit circle", "Hit circles", true, true, Still, DEFAULT, Some(K::HitCircle)),
    el("hitcircleoverlay", "Hit circle overlay", "Hit circles", true, false, Dash, DEFAULT, Some(K::HitCircleOverlay)),
    el("approachcircle", "Approach circle", "Hit circles", true, true, Still, DEFAULT, Some(K::ApproachCircle)),
    el("sliderstartcircle", "Slider start circle", "Hit circles", true, true, Still, "The hit circle is used.", Some(K::SliderStartCircle)),
    el("sliderstartcircleoverlay", "Slider start circle overlay", "Hit circles", true, false, Dash, "The hit circle overlay is used.", Some(K::HitCircleOverlay)),
    el("sliderendcircle", "Slider end circle", "Hit circles", true, true, Still, NONE_DRAWN, Some(K::SliderEndCircle)),
    el("sliderendcircleoverlay", "Slider end circle overlay", "Hit circles", true, false, Dash, NONE_DRAWN, Some(K::HitCircleOverlay)),
    el("lighting", "Hit lighting", "Hit circles", true, true, Still, "The default skin's is used (only with hit lighting on).", Some(K::Lighting)),
    el("followpoint", "Follow point", "Hit circles", true, false, Dash, DEFAULT, Some(K::FollowPoint)),
    el("default-0", "Number 0", "Numbers", true, false, Still, DEFAULT, Some(K::Number(0))),
    el("default-1", "Number 1", "Numbers", true, false, Still, DEFAULT, Some(K::Number(1))),
    el("default-2", "Number 2", "Numbers", true, false, Still, DEFAULT, Some(K::Number(2))),
    el("default-3", "Number 3", "Numbers", true, false, Still, DEFAULT, Some(K::Number(3))),
    el("default-4", "Number 4", "Numbers", true, false, Still, DEFAULT, Some(K::Number(4))),
    el("default-5", "Number 5", "Numbers", true, false, Still, DEFAULT, Some(K::Number(5))),
    el("default-6", "Number 6", "Numbers", true, false, Still, DEFAULT, Some(K::Number(6))),
    el("default-7", "Number 7", "Numbers", true, false, Still, DEFAULT, Some(K::Number(7))),
    el("default-8", "Number 8", "Numbers", true, false, Still, DEFAULT, Some(K::Number(8))),
    el("default-9", "Number 9", "Numbers", true, false, Still, DEFAULT, Some(K::Number(9))),
    el("reversearrow", "Reverse arrow", "Sliders", true, false, Still, DEFAULT, Some(K::ReverseArrow)),
    el("sliderscorepoint", "Slider tick", "Sliders", true, false, Still, DEFAULT, Some(K::SliderTick)),
    el("sliderb", "Slider ball", "Sliders", true, false, Plain, DEFAULT, Some(K::SliderBall)),
    el("sliderfollowcircle", "Slider follow circle", "Sliders", true, false, Dash, DEFAULT, Some(K::SliderFollowCircle)),
    el("cursor", "Cursor", "Cursor", true, false, Still, DEFAULT, Some(K::Cursor)),
    el("cursormiddle", "Cursor middle", "Cursor", true, false, Still, "None: the trail is short and in separate pieces.", Some(K::CursorMiddle)),
    el("cursortrail", "Cursor trail", "Cursor", true, false, Still, DEFAULT, Some(K::CursorTrail)),
    el("hit0", "Miss", "Judgements", true, false, Dash, DEFAULT, Some(K::Judgement(0))),
    el("hit50", "50", "Judgements", true, false, Dash, DEFAULT, Some(K::Judgement(50))),
    el("hit100", "100", "Judgements", true, false, Dash, DEFAULT, Some(K::Judgement(100))),
    el("hit100k", "100 (katu)", "Judgements", true, false, Dash, "The 100 is used.", Some(K::Judgement(100))),
    el("hit300", "300", "Judgements", true, false, Dash, DEFAULT, Some(K::Judgement(300))),
    el("hit300k", "300 (katu)", "Judgements", true, false, Dash, "The 300 is used.", Some(K::Judgement(300))),
    el("hit300g", "300 (geki)", "Judgements", true, false, Dash, "The 300 is used.", Some(K::Judgement(300))),
    el("star2", "Star (particles)", "Effects", true, false, Still, DEFAULT, Some(K::Star2)),
    Element { instead_of: Some("spinner-circle"), ..el("spinner-top", "Spinner top", "Spinner", true, false, Still, DEFAULT, Some(K::SpinnerTop)) },
    Element { instead_of: Some("spinner-circle"), ..el("spinner-middle", "Spinner middle", "Spinner", true, false, Still, DEFAULT, Some(K::SpinnerMiddle)) },
    Element { instead_of: Some("spinner-circle"), ..el("spinner-middle2", "Spinner middle 2", "Spinner", true, false, Still, DEFAULT, Some(K::SpinnerMiddle2)) },
    Element { instead_of: Some("spinner-circle"), ..el("spinner-bottom", "Spinner bottom", "Spinner", true, false, Still, DEFAULT, Some(K::SpinnerBottom)) },
    Element { instead_of: Some("spinner-circle"), ..el("spinner-glow", "Spinner glow", "Spinner", true, false, Still, DEFAULT, Some(K::SpinnerGlow)) },
    Element { instead_of: Some("spinner-top"), ..el("spinner-circle", "Spinner circle (old style)", "Spinner", true, false, Still, DEFAULT, Some(K::SpinnerCircle)) },
    Element { instead_of: Some("spinner-top"), ..el("spinner-background", "Spinner background (old style)", "Spinner", true, false, Still, DEFAULT, None) },
    Element { instead_of: Some("spinner-top"), ..el("spinner-metre", "Spinner meter (old style)", "Spinner", false, false, Still, DEFAULT, None) },
    el("spinner-approachcircle", "Spinner approach circle", "Spinner", true, false, Still, DEFAULT, Some(K::SpinnerApproachCircle)),
    el("spinner-spin", "Spinner \"Spin!\"", "Spinner", true, false, Still, DEFAULT, None),
    el("spinner-clear", "Spinner \"Clear!\"", "Spinner", true, false, Still, DEFAULT, None),
    el("spinner-rpm", "Spinner RPM box", "Spinner", false, false, Still, DEFAULT, None),
    el("scorebar-bg", "Health bar background", "Interface", false, false, Still, DEFAULT, None),
    el("scorebar-colour", "Health bar fill", "Interface", false, false, Dash, DEFAULT, None),
    el("menu-back", "Back button", "Interface", false, false, Dash, DEFAULT, None),
    el("play-skip", "Skip button", "Interface", false, false, Dash, DEFAULT, None),
    el("particle50", "50 particle", "Effects", true, false, Still, "None: the 50 is shown without particles.", None),
    el("particle100", "100 particle", "Effects", true, false, Still, "None: the 100 is shown without particles.", None),
    el("particle300", "300 particle", "Effects", true, false, Still, "None: the 300 is shown without particles.", None),
];

pub fn find(name: &str) -> Option<&'static Element> {
    STANDARD.iter().find(|e| e.name == name)
}

/// A picture's file stem split into the element it belongs to, its frame number when it is a frame of an animation, and whether it is
/// the @2x one: `"hitcircleoverlay-3@2x"` is `("hitcircleoverlay", Some(3), true)`, `"sliderb7"` is `("sliderb", Some(7), false)`.
/// Numbered elements that are not frames (`default-4`) stay whole.
pub fn split_name(stem: &str) -> (String, Option<u32>, bool) {
    let lower = stem.to_lowercase();
    let (base, hd) = match lower.strip_suffix("@2x") {
        Some(b) => (b.to_string(), true),
        None => (lower, false),
    };
    if find(&base).is_some() {
        return (base, None, hd);
    }
    if let Some((head, num)) = base.rsplit_once('-') {
        if let (Ok(n), Some(e)) = (num.parse::<u32>(), find(head)) {
            if e.frames == Frames::Dash {
                return (head.to_string(), Some(n), hd);
            }
        }
    }
    let digits = base.len() - base.trim_end_matches(|c: char| c.is_ascii_digit()).len();
    if digits > 0 {
        let head = &base[..base.len() - digits];
        if let (Ok(n), Some(e)) = (base[base.len() - digits..].parse::<u32>(), find(head)) {
            if e.frames == Frames::Plain {
                return (head.to_string(), Some(n), hd);
            }
        }
    }
    (base, None, hd)
}

/// Whether osu! draws the picture with its middle on its point (so trimming it must take the same from opposite sides).
pub fn is_centered(stem: &str) -> bool {
    find(&split_name(stem).0).is_some_and(|e| e.centered)
}

/// The standard elements a skin with these pictures (their file stems, any case, with or without `@2x` and frame numbers) leaves
/// out, in the order of the table. An element counts as there when the one it can stand in for is (the two spinner styles).
pub fn missing<'a>(stems: impl IntoIterator<Item = &'a str>) -> Vec<&'static Element> {
    let present: std::collections::HashSet<String> = stems.into_iter().map(|s| split_name(s).0).collect();
    STANDARD.iter().filter(|e| !present.contains(e.name) && !e.instead_of.is_some_and(|o| present.contains(o))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_split_into_element_frame_and_resolution() {
        assert_eq!(split_name("hitcircleoverlay-3@2x"), ("hitcircleoverlay".into(), Some(3), true));
        assert_eq!(split_name("sliderb7"), ("sliderb".into(), Some(7), false));
        assert_eq!(split_name("default-4"), ("default-4".into(), None, false));
        assert_eq!(split_name("Hit300K-12"), ("hit300k".into(), Some(12), false));
        assert_eq!(split_name("hitcircle@2x"), ("hitcircle".into(), None, true));
        assert_eq!(split_name("my-thing-2"), ("my-thing-2".into(), None, false));
        assert!(is_centered("reversearrow@2x") && is_centered("followpoint-5") && !is_centered("scorebar-bg") && !is_centered("unknown"));
    }

    #[test]
    fn a_skin_misses_what_it_has_no_picture_of_and_one_spinner_style_is_enough() {
        let have = ["hitcircle@2x", "sliderb0", "sliderb1", "spinner-circle", "default-1"];
        let gone: Vec<&str> = missing(have).iter().map(|e| e.name).collect();
        assert!(!gone.contains(&"hitcircle") && !gone.contains(&"sliderb") && !gone.contains(&"default-1"));
        assert!(gone.contains(&"approachcircle") && gone.contains(&"default-2"));
        assert!(!gone.contains(&"spinner-top"), "the old spinner style stands in for the new one");
        // every element with a template has a template the creator knows
        for e in STANDARD {
            if let Some(k) = e.template {
                let _ = crate::create::ElementDoc::template(k);
            }
        }
    }
}

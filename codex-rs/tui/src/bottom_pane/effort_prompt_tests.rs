use super::*;
use crate::terminal_palette::rgb_color;
use pretty_assertions::assert_eq;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::widgets::Widget;

#[test]
fn effort_tier_maps_only_max_and_ultra() {
    assert_eq!(
        [
            Some(&ReasoningEffort::Max),
            Some(&ReasoningEffort::Ultra),
            Some(&ReasoningEffort::XHigh),
            None,
        ]
        .map(EffortTier::from_effort),
        [Some(EffortTier::Max), Some(EffortTier::Ultra), None, None]
    );
}

#[test]
fn effort_animation_requires_motion_and_a_reliable_palette() {
    for (color_level, supported) in [
        (StdoutColorLevel::TrueColor, true),
        (StdoutColorLevel::Ansi256, true),
        (StdoutColorLevel::Ansi16, false),
        (StdoutColorLevel::Unknown, false),
    ] {
        assert_eq!(
            effort_animation_enabled(/*animations_enabled*/ true, color_level),
            supported
        );
        assert!(!effort_animation_enabled(
            /*animations_enabled*/ false,
            color_level,
        ));
    }
}

#[test]
fn prompt_accent_blends_with_the_terminal_foreground() {
    for (tier, fg, bg, expected) in [
        (
            EffortTier::Ultra,
            (224, 220, 214),
            (18, 22, 28),
            (191, 142, 249),
        ),
        (EffortTier::Max, (30, 32, 36), (250, 248, 244), (155, 88, 5)),
    ] {
        assert_eq!(
            tier.accent_color_for(Some(fg), Some(bg), StdoutColorLevel::TrueColor),
            Some(rgb_color(expected))
        );
    }
}

#[test]
fn prompt_accent_degrades_with_terminal_color_support() {
    let fg = (224, 220, 214);
    let bg = (18, 22, 28);

    assert!(matches!(
        EffortTier::Ultra.accent_color_for(Some(fg), Some(bg), StdoutColorLevel::Ansi256),
        Some(Color::Indexed(_))
    ));
    for (tier, color_level, expected) in [
        (
            EffortTier::Max,
            StdoutColorLevel::Ansi16,
            Some(Color::Yellow),
        ),
        (
            EffortTier::Ultra,
            StdoutColorLevel::Ansi16,
            Some(Color::Magenta),
        ),
        (EffortTier::Ultra, StdoutColorLevel::Unknown, None),
    ] {
        assert_eq!(
            tier.accent_color_for(Some(fg), Some(bg), color_level),
            expected
        );
    }
}

#[test]
fn max_and_ultra_prompts_render_their_accent_and_glyph() {
    let area = Rect::new(
        /*x*/ 0, /*y*/ 0, /*width*/ 1, /*height*/ 1,
    );
    for (tier, glyph, color) in [
        (EffortTier::Max, "›", Color::Yellow),
        (EffortTier::Ultra, "»", Color::Magenta),
    ] {
        let mut buf = Buffer::empty(area);
        tier.prompt_for(
            Some((224, 220, 214)),
            Some((18, 22, 28)),
            StdoutColorLevel::Ansi16,
        )
        .render(area, &mut buf);
        let prompt = &buf[(0, 0)];
        assert_eq!(prompt.symbol(), glyph);
        assert_eq!(prompt.style().fg, Some(color));
        assert!(prompt.style().add_modifier.contains(Modifier::BOLD));
    }
}

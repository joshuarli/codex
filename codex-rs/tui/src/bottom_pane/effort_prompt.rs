//! The static composer accent for the active Max or Ultra reasoning tier.

use codex_protocol::openai_models::ReasoningEffort;
use ratatui::style::Color;
use ratatui::style::Modifier;
use ratatui::style::Style;
use ratatui::text::Span;

use crate::color::blend;
use crate::color::is_light;
use crate::terminal_palette::StdoutColorLevel;
use crate::terminal_palette::best_color_for_level;
use crate::terminal_palette::default_bg;
use crate::terminal_palette::default_fg;
use crate::terminal_palette::effective_stdout_color_level;

const PROMPT_ACCENT_ALPHA: f32 = 0.86;

pub(crate) fn effort_animation_enabled(
    animations_enabled: bool,
    color_level: StdoutColorLevel,
) -> bool {
    animations_enabled
        && matches!(
            color_level,
            StdoutColorLevel::TrueColor | StdoutColorLevel::Ansi256
        )
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum EffortTier {
    Max,
    Ultra,
}

impl EffortTier {
    pub(crate) fn from_effort(effort: Option<&ReasoningEffort>) -> Option<Self> {
        match effort {
            Some(ReasoningEffort::Max) => Some(Self::Max),
            Some(ReasoningEffort::Ultra) => Some(Self::Ultra),
            _ => None,
        }
    }

    fn prompt_glyph(self) -> &'static str {
        match self {
            Self::Max => "›",
            Self::Ultra => "»",
        }
    }

    pub(super) fn accent_rgb(self, on_light_bg: bool) -> (u8, u8, u8) {
        match (self, on_light_bg) {
            (Self::Max, false) => (255, 178, 66),
            (Self::Max, true) => (176, 98, 0),
            (Self::Ultra, false) => (186, 130, 255),
            (Self::Ultra, true) => (124, 58, 217),
        }
    }

    fn accent_fallback(self) -> Color {
        match self {
            Self::Max => Color::Yellow,
            Self::Ultra => Color::Magenta,
        }
    }

    pub(crate) fn prompt(self) -> Span<'static> {
        self.prompt_for(default_fg(), default_bg(), effective_stdout_color_level())
    }

    fn prompt_for(
        self,
        terminal_fg: Option<(u8, u8, u8)>,
        terminal_bg: Option<(u8, u8, u8)>,
        color_level: StdoutColorLevel,
    ) -> Span<'static> {
        let color = self.accent_color_for(terminal_fg, terminal_bg, color_level);
        let mut style = Style::default().add_modifier(Modifier::BOLD);
        if let Some(color) = color {
            style = style.fg(color);
        }
        Span::styled(self.prompt_glyph(), style)
    }

    fn accent_color_for(
        self,
        terminal_fg: Option<(u8, u8, u8)>,
        terminal_bg: Option<(u8, u8, u8)>,
        color_level: StdoutColorLevel,
    ) -> Option<Color> {
        let on_light_bg = terminal_bg.is_some_and(is_light);
        let accent = self.accent_rgb(on_light_bg);
        let target = match terminal_fg {
            Some(fg) => blend(accent, fg, PROMPT_ACCENT_ALPHA),
            None => accent,
        };
        match color_level {
            StdoutColorLevel::TrueColor | StdoutColorLevel::Ansi256 => {
                Some(best_color_for_level(target, color_level))
            }
            StdoutColorLevel::Ansi16 => Some(self.accent_fallback()),
            StdoutColorLevel::Unknown => None,
        }
    }
}

#[cfg(test)]
#[path = "effort_prompt_tests.rs"]
mod tests;

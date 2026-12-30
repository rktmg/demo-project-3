//! The centralised theme: colour tokens, state colouring, typography, metrics (radius, border, shadow, bevel, spacing).
//! One `Theme` value drives every widget; a variant is the same token set with other values.
//! The palette is original to YamAarStudio (it is not a copy of any other DAW's skin).

use yamaar_gfx::{Color, Shadow, Weight};

/// Interaction state of a control.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct WidgetState {
    pub hovered: bool,
    pub pressed: bool,
    pub focused: bool,
    /// Keyboard focus should be drawn as a ring (set after Tab navigation, hidden after mouse use).
    pub focus_visible: bool,
    pub disabled: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StateKind {
    Normal,
    Hover,
    Pressed,
    Focused,
    Disabled,
}

impl WidgetState {
    pub fn kind(&self) -> StateKind {
        if self.disabled {
            StateKind::Disabled
        } else if self.pressed {
            StateKind::Pressed
        } else if self.hovered {
            StateKind::Hover
        } else if self.focused {
            StateKind::Focused
        } else {
            StateKind::Normal
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextRole {
    Caption,
    Label,
    Body,
    Title,
    Heading,
    /// Tabular numbers (time displays, values).
    Value,
}

/// How strongly a surface is raised from the window background.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Surface {
    Transparent,
    Background,
    Panel,
    Raised,
    Inset,
}

#[derive(Clone, Debug)]
pub struct Colors {
    pub background: Color,
    pub panel: Color,
    pub raised: Color,
    pub inset: Color,
    pub control: Color,
    pub control_hover: Color,
    pub control_pressed: Color,
    pub control_disabled: Color,
    pub border: Color,
    pub border_strong: Color,
    pub border_focus: Color,
    pub text: Color,
    pub text_secondary: Color,
    pub text_disabled: Color,
    pub text_on_accent: Color,
    pub accent: Color,
    pub accent_hover: Color,
    pub accent_pressed: Color,
    pub accent_dim: Color,
    pub success: Color,
    pub warning: Color,
    pub danger: Color,
    pub bevel_light: Color,
    pub bevel_dark: Color,
    pub shadow: Color,
    pub selection: Color,
    pub grid_minor: Color,
    pub grid_major: Color,
    pub scrim: Color,
}

#[derive(Clone, Debug)]
pub struct Metrics {
    pub radius_sm: f32,
    pub radius_md: f32,
    pub radius_lg: f32,
    pub border: f32,
    pub focus_ring: f32,
    pub space_xs: f32,
    pub space_sm: f32,
    pub space_md: f32,
    pub space_lg: f32,
    pub space_xl: f32,
    pub control_height: f32,
    pub control_height_sm: f32,
    pub scrollbar: f32,
    pub splitter: f32,
    pub tab_height: f32,
    pub menu_item_height: f32,
    /// 0..1 strength of the top-to-bottom gradient on raised controls.
    pub depth: f32,
    pub shadow: Shadow,
    pub shadow_popup: Shadow,
}

#[derive(Clone, Debug)]
pub struct Typography {
    pub caption: f32,
    pub label: f32,
    pub body: f32,
    pub title: f32,
    pub heading: f32,
    pub value: f32,
}

#[derive(Clone, Debug)]
pub struct Theme {
    pub name: &'static str,
    pub colors: Colors,
    pub metrics: Metrics,
    pub typography: Typography,
}

impl Theme {
    fn base(
        name: &'static str,
        accent: Color,
        accent_hover: Color,
        accent_pressed: Color,
        tint: i16,
    ) -> Theme {
        // `tint` shifts the neutral greys slightly (cool vs warm).
        let n = |r: i16, g: i16, b: i16| {
            Color::rgb(
                (r + tint).clamp(0, 255) as u8,
                g.clamp(0, 255) as u8,
                (b - tint).clamp(0, 255) as u8,
            )
        };
        Theme {
            name,
            colors: Colors {
                background: n(18, 20, 25),
                panel: n(27, 30, 37),
                raised: n(37, 41, 51),
                inset: n(15, 17, 21),
                control: n(50, 55, 68),
                control_hover: n(60, 66, 81),
                control_pressed: n(40, 44, 55),
                control_disabled: n(33, 36, 44),
                border: n(48, 53, 66),
                border_strong: n(74, 81, 99),
                border_focus: accent,
                text: Color::rgb(230, 233, 241),
                text_secondary: Color::rgb(150, 158, 176),
                text_disabled: Color::rgb(92, 98, 112),
                text_on_accent: Color::rgb(10, 14, 20),
                accent,
                accent_hover,
                accent_pressed,
                accent_dim: accent.with_alpha(70),
                success: Color::rgb(76, 214, 148),
                warning: Color::rgb(255, 196, 77),
                danger: Color::rgb(255, 92, 112),
                bevel_light: Color::rgba(255, 255, 255, 26),
                bevel_dark: Color::rgba(0, 0, 0, 70),
                shadow: Color::rgba(0, 0, 0, 150),
                selection: accent.with_alpha(110),
                grid_minor: Color::rgba(255, 255, 255, 10),
                grid_major: Color::rgba(255, 255, 255, 24),
                scrim: Color::rgba(0, 0, 0, 90),
            },
            metrics: Metrics {
                radius_sm: 3.0,
                radius_md: 5.0,
                radius_lg: 8.0,
                border: 1.0,
                focus_ring: 2.0,
                space_xs: 2.0,
                space_sm: 4.0,
                space_md: 8.0,
                space_lg: 12.0,
                space_xl: 16.0,
                control_height: 26.0,
                control_height_sm: 20.0,
                scrollbar: 10.0,
                splitter: 5.0,
                tab_height: 30.0,
                menu_item_height: 24.0,
                depth: 0.55,
                shadow: Shadow {
                    dx: 0.0,
                    dy: 2.0,
                    blur: 8.0,
                    spread: 0.0,
                    color: Color::rgba(0, 0, 0, 110),
                },
                shadow_popup: Shadow {
                    dx: 0.0,
                    dy: 6.0,
                    blur: 18.0,
                    spread: 0.0,
                    color: Color::rgba(0, 0, 0, 170),
                },
            },
            typography: Typography {
                caption: 10.0,
                label: 11.0,
                body: 12.0,
                title: 14.0,
                heading: 18.0,
                value: 13.0,
            },
        }
    }

    /// Cool slate with a teal accent.
    pub fn studio() -> Theme {
        Theme::base(
            "Studio",
            Color::rgb(46, 196, 182),
            Color::rgb(78, 218, 204),
            Color::rgb(30, 160, 148),
            0,
        )
    }

    /// The second accent theme: same tokens, slightly warmer neutrals and a violet accent.
    pub fn violet() -> Theme {
        Theme::base(
            "Violet",
            Color::rgb(176, 108, 255),
            Color::rgb(196, 140, 255),
            Color::rgb(142, 78, 226),
            4,
        )
    }

    pub fn surface_color(&self, s: Surface) -> Color {
        match s {
            Surface::Transparent => Color::TRANSPARENT,
            Surface::Background => self.colors.background,
            Surface::Panel => self.colors.panel,
            Surface::Raised => self.colors.raised,
            Surface::Inset => self.colors.inset,
        }
    }

    /// Font size, weight for a text role.
    pub fn text_style(&self, role: TextRole) -> (f32, Weight) {
        let t = &self.typography;
        match role {
            TextRole::Caption => (t.caption, Weight::Regular),
            TextRole::Label => (t.label, Weight::Regular),
            TextRole::Body => (t.body, Weight::Regular),
            TextRole::Title => (t.title, Weight::Bold),
            TextRole::Heading => (t.heading, Weight::Bold),
            TextRole::Value => (t.value, Weight::Regular),
        }
    }

    /// Fill (top, bottom) of a normal raised control in the given state; the gradient strength is `metrics.depth`.
    pub fn control_fill(&self, st: &WidgetState) -> (Color, Color) {
        let c = &self.colors;
        let base = match st.kind() {
            StateKind::Disabled => c.control_disabled,
            StateKind::Pressed => c.control_pressed,
            StateKind::Hover => c.control_hover,
            _ => c.control,
        };
        let d = self.metrics.depth * 0.22;
        if st.pressed {
            (base.darken(d * 0.5), base)
        } else {
            (base.lighten(d), base.darken(d * 0.6))
        }
    }

    pub fn accent_fill(&self, st: &WidgetState) -> (Color, Color) {
        let c = &self.colors;
        let base = match st.kind() {
            StateKind::Disabled => c.accent.lerp(c.control_disabled, 0.7),
            StateKind::Pressed => c.accent_pressed,
            StateKind::Hover => c.accent_hover,
            _ => c.accent,
        };
        let d = self.metrics.depth * 0.18;
        (base.lighten(d), base.darken(d * 0.6))
    }

    pub fn text_color(&self, st: &WidgetState) -> Color {
        if st.disabled {
            self.colors.text_disabled
        } else {
            self.colors.text
        }
    }

    pub fn border_color(&self, st: &WidgetState) -> Color {
        if st.disabled {
            self.colors.border
        } else if st.focused && st.focus_visible {
            self.colors.border_focus
        } else if st.hovered {
            self.colors.border_strong
        } else {
            self.colors.border
        }
    }
}

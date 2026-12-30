//! A control of a Dashboard page: what it says, what it does, where it is.

use super::kit::Kit;
use super::DashAction;
use crate::glyphs::Glyph;
use yamaar_gfx::Rect;

/// How a control is drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CtlLook {
    /// The page draws it itself (a card, a row, a star).
    Own,
    Button,
    Primary,
    /// A box with a tick and its label.
    Toggle,
    Field(&'static str, Option<Glyph>),
    /// The text a field shows is the control's label.
    Star,
}

#[derive(Clone, Debug)]
pub struct Ctl {
    pub label: String,
    pub action: DashAction,
    pub rect: Rect,
    /// Lit: chosen, switched on, or being typed into.
    pub on: bool,
    /// False: drawn dimmed. A dimmed control still answers a press where it has something to explain.
    pub enabled: bool,
    pub look: CtlLook,
}

impl Ctl {
    pub fn new(label: impl Into<String>, action: DashAction, rect: Rect, look: CtlLook) -> Ctl {
        Ctl {
            label: label.into(),
            action,
            rect,
            on: false,
            enabled: true,
            look,
        }
    }
    pub fn on(mut self, on: bool) -> Ctl {
        self.on = on;
        self
    }
    pub fn enabled(mut self, enabled: bool) -> Ctl {
        self.enabled = enabled;
        self
    }

    pub(crate) fn draw(&self, k: &mut Kit) {
        let r = self.rect;
        match self.look {
            CtlLook::Own => {}
            CtlLook::Button => k.button(r, &self.label, self.on, self.enabled),
            CtlLook::Primary => k.primary(r, &self.label, self.enabled),
            CtlLook::Toggle => k.toggle(r, &self.label, self.on),
            CtlLook::Field(hint, g) => k.field(r, &self.label, hint, self.on, g),
            CtlLook::Star => k.star(r.x + r.w * 0.5, r.y + r.h * 0.5, self.on),
        }
    }
}

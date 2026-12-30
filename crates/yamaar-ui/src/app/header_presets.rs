//! The header BPM and SIGNATURE fields' right-click preset menus (`BpmField::showPresets`, `SigField::showPresets`).
//! Each applies its chosen value exactly as a typed drag release does: one undo step, same validation, same tooltip.

use super::arr::{MenuItem, Popup, PopupKind};
use super::*;

impl StudioApp {
    /// Right button on the header BPM / SIGNATURE fields: opens the presets menu.
    pub(super) fn header_preset_context_click(&mut self, x: f32, y: f32) -> bool {
        if self.bpm_edit.is_some() || self.sig_edit.is_some() {
            return false; // mid-edit, a right-click does nothing, as in the original (`isBeingEdited()` guard)
        }
        if hit(Rect::new(566.0, 8.0, 76.0, 36.0), x, y) {
            let now = self.header_bpm().unwrap_or(120.0);
            let items = crate::studio::BPM_PRESETS
                .iter()
                .enumerate()
                .map(|(i, v)| {
                    MenuItem::ticked(
                        i as u32 + 1,
                        &format!("{} BPM", *v as i64),
                        true,
                        (now - v).abs() < 0.005,
                    )
                })
                .collect();
            self.popup = Some(Popup::new(PopupKind::BpmPresets, x, y, 0.0, items, None));
            return true;
        }
        if hit(Rect::new(650.0, 8.0, 72.0, 36.0), x, y) {
            let (n, d) = crate::studio::parse_signature_entry(&self.studio.header.signature)
                .unwrap_or((4, 4));
            let items = crate::studio::SIG_PRESETS
                .iter()
                .enumerate()
                .map(|(i, (pn, pd))| {
                    MenuItem::ticked(
                        i as u32 + 1,
                        &format!("{pn}/{pd}"),
                        true,
                        *pn == n && *pd == d,
                    )
                })
                .collect();
            self.popup = Some(Popup::new(PopupKind::SigPresets, x, y, 0.0, items, None));
            return true;
        }
        false
    }

    pub(super) fn bpm_preset_action(&mut self, id: u32) {
        let Some(&v) = crate::studio::BPM_PRESETS.get(id as usize - 1) else {
            return;
        };
        let shown = format!("{v:.2}");
        if !self.typed_setting(self.header_tempo_command(v)) {
            self.studio.header.bpm = shown.clone();
        }
        self.studio.status_message = format!("Tempo {shown} BPM.");
        self.mark_dirty();
        self.studio.refresh_position();
    }

    pub(super) fn sig_preset_action(&mut self, id: u32) {
        let Some(&(num, den)) = crate::studio::SIG_PRESETS.get(id as usize - 1) else {
            return;
        };
        let shown = format!("{num}/{den}");
        if !self.typed_setting(yamaar_edit::manager::ProjectCommand::SetTimeSignature {
            numerator: num,
            denominator: den,
        }) {
            self.studio.header.signature = shown.clone();
        }
        self.studio.status_message = format!("Time signature {shown}.");
        self.mark_dirty();
        self.studio.refresh_position();
    }
}

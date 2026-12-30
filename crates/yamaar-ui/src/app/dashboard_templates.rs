//! The Dashboard's Project Templates page: choosing a template, its settings (name, tempo, time signature, metronome),
//! and the custom templates (saved from the open project, listed, deleted after a confirmation). The app layer writes and
//! reads the template files; this module only queues those requests and keeps the choices.

use super::*;
use crate::browser::{ProjectRequest, TemplateSettings, TemplateSource};
use crate::dashboard::{
    DashAction, KEY_NAMES, KEY_SCALES, TEMPLATES, TEMPO_MAX, TEMPO_MIN, TIME_SIGNATURES,
};

impl StudioApp {
    /// Replaces the custom templates the Dashboard lists (the app layer reads them from the templates folder).
    pub fn set_custom_templates(&mut self, templates: Vec<(String, String)>) {
        self.dashboard.custom_templates = templates;
        let total = TEMPLATES.len() + self.dashboard.custom_templates.len();
        if self.dashboard.template_selected >= total {
            self.dashboard.template_selected = 0;
        }
        if self
            .dashboard
            .template_delete_pending
            .is_some_and(|k| k >= self.dashboard.custom_templates.len())
        {
            self.dashboard.template_delete_pending = None;
        }
    }

    /// The settings the Templates page holds, as the request for a new project from its selected template.
    pub(super) fn dashboard_template_settings(&self) -> Option<TemplateSettings> {
        let st = &self.dashboard;
        let source = if let Some((name, _)) = TEMPLATES.get(st.template_selected) {
            TemplateSource::Builtin((*name).into())
        } else {
            let k = st.template_selected - TEMPLATES.len();
            TemplateSource::File(st.custom_templates.get(k)?.1.clone())
        };
        let (sig_num, sig_den) = TIME_SIGNATURES[st.template_sig.min(TIME_SIGNATURES.len() - 1)];
        Some(TemplateSettings {
            source,
            name: st.template_name.trim().to_string(),
            bpm: st.template_bpm,
            sig_num,
            sig_den,
            metronome: st.template_metronome,
            key: (st.template_key > 0)
                .then(|| (st.template_key as i64 - 1, st.template_scale as i64)),
        })
    }

    /// The Templates page actions (see `DashAction`).
    pub(super) fn dashboard_template_action(&mut self, a: DashAction) {
        match a {
            DashAction::SelectTemplate(i) => {
                let total = TEMPLATES.len() + self.dashboard.custom_templates.len();
                if i < total {
                    self.dashboard.template_selected = i;
                    // the template's own tempo, metronome and key are the start; the page can change them
                    let own = crate::dashboard::templates::preview_of(&self.dashboard, i)
                        .map(|s| (s.bpm, s.metronome, s.key));
                    if let Some((bpm, metronome, key)) = own {
                        let d = &mut self.dashboard;
                        if (TEMPO_MIN..=TEMPO_MAX).contains(&bpm) {
                            d.template_bpm = bpm;
                        }
                        d.template_metronome = metronome;
                        d.template_key = key.map_or(0, |k| k.0 + 1);
                        d.template_scale = key.map_or(0, |k| k.1);
                    }
                }
            }
            DashAction::CreateFromTemplate => {
                if let Some(settings) = self.dashboard_template_settings() {
                    self.guard_unsaved(arr::Discard::NewFromTemplate(settings));
                }
            }
            DashAction::TemplateBpm(d) => {
                let bpm = (self.dashboard.template_bpm + d as f64).clamp(TEMPO_MIN, TEMPO_MAX);
                self.dashboard.template_bpm = bpm;
            }
            DashAction::TemplateSignature(d) => {
                let n = TIME_SIGNATURES.len() as i32;
                self.dashboard.template_sig =
                    (self.dashboard.template_sig as i32 + d).rem_euclid(n) as usize;
            }
            DashAction::TemplateKey(d) => {
                let n = KEY_NAMES.len() as i32;
                self.dashboard.template_key =
                    (self.dashboard.template_key as i32 + d).rem_euclid(n) as usize;
            }
            DashAction::TemplateScale(d) => {
                if self.dashboard.template_key > 0 {
                    let n = KEY_SCALES as i32;
                    self.dashboard.template_scale =
                        (self.dashboard.template_scale as i32 + d).rem_euclid(n) as usize;
                }
            }
            DashAction::TemplateMetronome => {
                self.dashboard.template_metronome = !self.dashboard.template_metronome;
            }
            DashAction::FocusTemplateName => self.dashboard.template_name_focus = true,
            DashAction::SaveCustomTemplate => {
                let name = self.dashboard.template_name.trim().to_string();
                self.project_requests
                    .push(ProjectRequest::SaveTemplate(name));
            }
            DashAction::DeleteCustomTemplate(k) => {
                if k < self.dashboard.custom_templates.len() {
                    self.dashboard.template_delete_pending = Some(k);
                }
            }
            DashAction::ConfirmDeleteTemplate => {
                if let Some(k) = self.dashboard.template_delete_pending.take() {
                    if let Some((_, path)) = self.dashboard.custom_templates.get(k).cloned() {
                        self.project_requests
                            .push(ProjectRequest::DeleteTemplate(path));
                    }
                }
            }
            DashAction::CancelDeleteTemplate => self.dashboard.template_delete_pending = None,
            other => self.theme_action(other),
        }
    }
}

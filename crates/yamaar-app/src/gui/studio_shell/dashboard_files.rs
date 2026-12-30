//! What the Dashboard shows of project files: their tracks, clips and tempo. The files are read on a thread of their own,
//! each one once (and again after it was saved), so a slow disk or a very long song never holds the interface up.

use super::*;
use std::collections::HashMap;
use std::sync::mpsc;
use yamaar_ui::dashboard::ProjectSummary;

/// A larger file is not read for its cover.
const MAX_BYTES: u64 = 64 * 1024 * 1024;
/// How often the files that are shown are looked at for a newer version.
const LOOK_AGAIN: Duration = Duration::from_secs(1);

type Answer = (String, Option<ProjectSummary>);

#[derive(Default)]
pub(super) struct ProjectFiles {
    /// Size and time of the version that was read last, by path.
    seen: HashMap<String, (u64, Option<std::time::SystemTime>)>,
    looked: Option<Instant>,
    running: Option<mpsc::Receiver<Answer>>,
}

impl ProjectFiles {
    pub fn reading(&self) -> bool {
        self.running.is_some()
    }
}

fn read(path: &str) -> Option<ProjectSummary> {
    let text = std::fs::read_to_string(path).ok()?;
    let p = yamaar_project::read_project_str(&text).ok()?;
    Some(ProjectSummary::from_project(&p))
}

impl StudioShell {
    /// Once per frame while the Dashboard is shown.
    pub(super) fn drive_dashboard(&mut self) {
        if self.app.screen != Screen::Dashboard {
            return;
        }
        self.sync_dashboard_facts();
        if let Some(rx) = &self.summaries.running {
            loop {
                match rx.try_recv() {
                    Ok((path, summary)) => {
                        self.app.set_project_summary(&path, summary);
                        self.dirty = true;
                    }
                    Err(mpsc::TryRecvError::Empty) => return,
                    Err(mpsc::TryRecvError::Disconnected) => break,
                }
            }
            self.summaries.running = None;
        }
        let wanted = self.app.wanted_project_summaries();
        let files = &mut self.summaries;
        let due = files.looked.is_none_or(|t| t.elapsed() >= LOOK_AGAIN);
        if !due && wanted.iter().all(|p| files.seen.contains_key(p)) {
            return;
        }
        files.looked = Some(Instant::now());
        let mut todo = Vec::new();
        for path in wanted {
            let Ok(m) = std::fs::metadata(&path) else {
                continue;
            };
            let now = (m.len(), m.modified().ok());
            if m.is_file() && files.seen.get(&path) != Some(&now) {
                files.seen.insert(path.clone(), now);
                if m.len() <= MAX_BYTES {
                    todo.push(path);
                }
            }
        }
        if todo.is_empty() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        files.running = Some(rx);
        std::thread::spawn(move || {
            for path in todo {
                let answer = read(&path);
                if tx.send((path, answer)).is_err() {
                    return; // the shell is gone
                }
            }
        });
    }

    /// The open project's file and the interface language, as the Dashboard names them.
    fn sync_dashboard_facts(&mut self) {
        let st = &self.app.studio.settings;
        let (name, count) = (st.language_name(), st.languages.len());
        let d = &mut self.app.dashboard;
        if d.open_key != self.project_path || d.language != name || d.languages != count {
            d.open_key = self.project_path.clone();
            d.language = name;
            d.languages = count;
            self.dirty = true;
        }
    }
}

/// What each built-in template makes, read from the projects the templates build.
pub(super) fn template_previews() -> Vec<ProjectSummary> {
    yamaar_ui::dashboard::TEMPLATES
        .iter()
        .map(|(name, _)| ProjectSummary::from_project(&crate::templates::build(name, 120.0, 4)))
        .collect()
}

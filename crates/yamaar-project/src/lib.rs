//! yamaar-project — project serialisation (own JSON), v1–v20 reading, writing, atomic save, backup, quarantine, recovery files.
//! Standard library only.

pub mod json;
pub mod migrate;
pub mod recovery;
pub mod store;

use yamaar_core::{YamAarError, YamAarResult};
use yamaar_model::Project;

/// Parse project text into a model. Unknown keys and sections are preserved inside the model.
pub fn read_project_str(text: &str) -> YamAarResult<Project> {
    let v = json::parse(text, json::DEFAULT_MAX_DEPTH)?;
    Project::from_value(&v)
}

/// Serialise a project in the original file layout: 1-space indent, trailing newline.
pub fn write_project_string(p: &Project) -> String {
    let mut s = json::write(&p.to_value(), 1);
    s.push('\n');
    s
}

pub fn read_project_bytes(bytes: &[u8]) -> YamAarResult<Project> {
    let text = std::str::from_utf8(bytes).map_err(|e| {
        YamAarError::Parse(format!(
            "file is not valid UTF-8 (byte {})",
            e.valid_up_to()
        ))
    })?;
    read_project_str(text)
}

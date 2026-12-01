//! What this computer remembers about projects, kept outside them: which recordings the person here linked or agreed
//! to use, and whether the project had a password. A project folder can come from someone else, so what it says about
//! itself is not enough for either.
//!
//! Kept in memory, and also in a file once [`use_file`] names one (the app and the command line do; tests do not). A
//! file that cannot be read counts as empty, which only means being asked again.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Known {
    /// Recordings' places, exactly as the project file writes them.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    links: BTreeSet<String>,
    #[serde(default)]
    protected: bool,
}

/// By project id.
type Projects = BTreeMap<String, Known>;

#[derive(Default)]
struct Store {
    file: Option<PathBuf>,
    projects: Projects,
}

static STORE: Mutex<Store> = Mutex::new(Store { file: None, projects: BTreeMap::new() });

fn store() -> MutexGuard<'static, Store> {
    let mut s = STORE.lock().unwrap_or_else(|e| e.into_inner());
    // Another copy of the program may have written since; what is in memory only (a write that failed) stays.
    if let Some(p) = s.file.as_deref().and_then(read) {
        for (id, known) in p {
            let mine = s.projects.entry(id).or_default();
            mine.links.extend(known.links);
            mine.protected = known.protected;
        }
    }
    s
}

fn read(file: &Path) -> Option<Projects> {
    serde_json::from_str(&std::fs::read_to_string(file).ok()?).ok()
}

fn change(id: &str, f: impl FnOnce(&mut Known)) {
    // A project with no id (older than phase 4, not yet opened) cannot be told from another.
    if id.is_empty() {
        return;
    }
    let mut s = store();
    f(s.projects.entry(id.to_string()).or_default());
    if let Some(file) = s.file.clone() {
        if let Some(d) = file.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        if let Ok(json) = serde_json::to_string_pretty(&s.projects) {
            let _ = crate::project::write_atomic(&file, (json + "\n").as_bytes());
        }
    }
}

/// Keep the memory in this file from now on.
pub fn use_file(path: &Path) {
    STORE.lock().unwrap_or_else(|e| e.into_inner()).file = Some(path.to_path_buf());
}

/// Whether the person here linked this recording, or agreed to use it, in this project.
/// Keyed by the id written in the project file, so a crafted project that copies a known id can reach
/// only files the person here already agreed to; the agreement never widens to a new path.
pub fn link_agreed(id: &str, source: &str) -> bool {
    !id.is_empty() && store().projects.get(id).is_some_and(|k| k.links.contains(source))
}

pub fn agree_link(id: &str, source: &str) {
    change(id, |k| {
        k.links.insert(source.to_string());
    });
}

/// Whether the project was password protected when last used here.
pub fn was_protected(id: &str) -> bool {
    !id.is_empty() && store().projects.get(id).is_some_and(|k| k.protected)
}

pub fn set_protected(id: &str, protected: bool) {
    if was_protected(id) != protected {
        change(id, |k| k.protected = protected);
    }
}

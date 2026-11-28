mod antigravity;
mod codex;

use crate::domain::{AppError, SourceKind, ThreadSummary};
use std::path::{Path, PathBuf};

#[derive(Debug)]
pub struct ScanResult {
    pub threads: Vec<ThreadSummary>,
    pub scanned_files: usize,
    pub unreadable_files: usize,
}

pub fn scan_source(kind: SourceKind, root: &Path) -> Result<ScanResult, AppError> {
    match kind {
        SourceKind::Codex => codex::scan_source(root),
        SourceKind::Antigravity => antigravity::scan_source(root),
    }
}

pub fn watch_path(kind: SourceKind, root: &Path) -> PathBuf {
    match kind {
        SourceKind::Codex => root.join("sessions"),
        SourceKind::Antigravity => root.join("brain"),
    }
}

pub fn detect_default_root(kind: SourceKind) -> Option<PathBuf> {
    match kind {
        SourceKind::Codex => {
            let candidate = std::env::var_os("CODEX_HOME")
                .map(PathBuf::from)
                .or_else(|| dirs::home_dir().map(|home| home.join(".codex")));
            candidate.filter(|path| path.join("sessions").is_dir())
        }
        SourceKind::Antigravity => {
            let candidate = std::env::var_os("ANTIGRAVITY_HOME")
                .map(PathBuf::from)
                .or_else(|| dirs::home_dir().map(|home| home.join(".gemini").join("antigravity")));
            candidate.filter(|path| path.join("brain").is_dir())
        }
    }
}

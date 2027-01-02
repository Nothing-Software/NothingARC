//! Best-effort quota snapshots in Rune's rebuildable cache. No tokens or profile names.
use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;

use opencode_kit::client::CodexLimits;

static IO: Mutex<()> = Mutex::new(());

fn path(id: &str) -> Option<PathBuf> {
    if !id.starts_with("cred_") || !id.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_') {
        return None;
    }
    Some(
        crate::dirs::cache()?
            .join("codex-limits")
            .join(format!("{id}.json")),
    )
}

pub(super) fn load(id: &str) -> Option<CodexLimits> {
    let path = path(id)?;
    let bytes = fs::read(path).ok()?;
    let limits: CodexLimits = serde_json::from_slice(&bytes).ok()?;
    (limits.credential_id == id
        && !limits.windows.is_empty()
        && limits.observed_at <= crate::wall_ms())
    .then_some(limits)
}

pub(super) fn store(limits: &CodexLimits) -> Option<()> {
    let _guard = IO.lock().ok()?;
    let id = &limits.credential_id;
    if load(id).is_some_and(|last| last.observed_at >= limits.observed_at) {
        return Some(());
    }
    let path = path(id)?;
    fs::create_dir_all(path.parent()?).ok()?;
    let temp = path.with_extension(format!("{}.tmp", std::process::id()));
    fs::write(&temp, serde_json::to_vec(limits).ok()?).ok()?;
    fs::rename(temp, path).ok()
}

pub(super) fn forget(id: &str) {
    if let Some(path) = path(id)
        && let Ok(_guard) = IO.lock()
    {
        let _ = fs::remove_file(path);
    }
}

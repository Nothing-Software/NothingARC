//! Locate the bundled App Server for the local service and legacy Codex profiles.
use std::path::PathBuf;
use std::sync::OnceLock;

pub(crate) fn bundled_codex() -> Option<PathBuf> {
    static PATH: OnceLock<Option<PathBuf>> = OnceLock::new();
    PATH.get_or_init(|| {
        let exe = std::env::current_exe().ok()?;
        let directory = exe.parent()?;
        #[cfg(target_os = "macos")]
        let resources = directory.parent()?.join("Resources");
        #[cfg(target_os = "macos")]
        let directory = if directory.ends_with("Contents/MacOS") {
            resources.as_path()
        } else {
            directory
        };
        let binary = directory
            .join("arc-quota-server/bin")
            .join(if cfg!(windows) {
                "codex-app-server.exe"
            } else {
                "codex-app-server"
            });
        binary.is_file().then_some(binary)
    })
    .clone()
}

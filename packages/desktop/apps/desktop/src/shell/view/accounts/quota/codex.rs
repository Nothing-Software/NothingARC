//! Read the signed-in Codex profile via its documented stdio App Server protocol.

use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

use super::super::{Content, PANEL, Panel};
use super::{Snapshot, State, Window};
use crate::App;

const TIMEOUT: Duration = Duration::from_secs(12);
const REFRESH_INTERVAL: Duration = Duration::from_secs(60);
const MAX_FRAME: u64 = 256 * 1024;
static NEXT_REQUEST: AtomicU64 = AtomicU64::new(1);
static PROFILE_IO: Mutex<()> = Mutex::new(());

pub(in super::super) fn refresh(app: &mut App) {
    if !app
        .live_server_ref()
        .is_some_and(|server| server.is_local())
    {
        return;
    }
    let Panel::Open {
        content: Content::Live(state),
        ..
    } = app.kernel.slots.get_mut(&PANEL)
    else {
        return;
    };
    if matches!(state, State::Loading { .. }) {
        return;
    }
    let Some(binary) = executable() else {
        return;
    };
    let request = NEXT_REQUEST.fetch_add(1, Ordering::Relaxed);
    let previous = match std::mem::replace(state, State::Unavailable) {
        State::Ready { snapshot, .. } => Some(snapshot),
        State::Failed { previous, .. } => previous,
        _ => None,
    };
    *state = State::Loading { request, previous };
    app.job_after(Duration::ZERO, move |_| {
        let result = if bundled().as_ref() == Some(&binary) {
            profiles_root().and_then(|root| read_profiles(&binary, &root))
        } else {
            read_limits(&binary, None).map(|snapshot| vec![snapshot])
        };
        Box::new(move |app: &mut App, _: &mut rune::Tx| {
            let Panel::Open {
                content: Content::Live(state),
                ..
            } = app.kernel.slots.get_mut(&PANEL)
            else {
                return;
            };
            if !matches!(state, State::Loading { request: id, .. } if *id == request) {
                return;
            }
            let State::Loading { previous, .. } = state else { return };
            *state = match result {
                Some(mut snapshot) => {
                    if let Some(previous) = previous.take() {
                        for item in &mut snapshot {
                            if !item.stale { continue }
                            if let Some(old) = previous.iter().find(|old|
                                old.profile == item.profile && old.account == item.account
                            ) {
                                item.windows.clone_from(&old.windows);
                                item.observed_at = old.observed_at;
                            }
                        }
                    }
                    State::Ready { request, snapshot }
                },
                None => {
                    State::Failed { request, previous: previous.take() }
                }
            };
            app.job_after(REFRESH_INTERVAL, move |_| {
                Box::new(move |app: &mut App, _: &mut rune::Tx| {
                    if matches!(
                        app.kernel.slots.get(&PANEL),
                        Panel::Open {
                            content: Content::Live(State::Ready { request: id, .. } | State::Failed { request: id, .. }),
                            ..
                        } if *id == request
                    ) {
                        refresh(app);
                    }
                })
            });
        })
    });
}

fn read_profiles(binary: &Path, root: &Path) -> Option<Vec<Snapshot>> {
    // Logout and reads share the same OS credential entry. A read may renew it.
    let _guard = PROFILE_IO.lock().ok()?;
    let profiles = profiles(root);
    let mut results = Vec::with_capacity(profiles.len());
    for pair in profiles.chunks(2) {
        std::thread::scope(|scope| {
            let second = pair.get(1).map(|(profile, account)| {
                scope.spawn(move || profile_limits(binary, profile, account))
            });
            results.push(profile_limits(binary, &pair[0].0, &pair[0].1));
            if let Some(second) = second {
                results.push(second.join().expect("quota read worker panicked"));
            }
        });
    }
    Some(results)
}

fn profile_limits(binary: &Path, profile: &Path, account: &str) -> Snapshot {
    if let Some(mut snapshot) = read_limits(binary, Some(profile))
        && snapshot.account == account
    {
        snapshot.profile = Some(profile.to_owned());
        return snapshot;
    }
    Snapshot {
        account: account.to_owned(),
        windows: Vec::new(),
        observed_at: 0,
        profile: Some(profile.to_owned()),
        stale: true,
    }
}

fn executable() -> Option<PathBuf> {
    if let Some(binary) = bundled() {
        return Some(binary);
    }
    if let Some(path) = std::env::var_os("ARC_CODEX_EXECUTABLE") {
        let path = PathBuf::from(path);
        return (path.is_absolute() && path.is_file()).then_some(path);
    }
    #[cfg(windows)]
    {
        // Only discover the Microsoft Store package automatically. Workspace executables and
        // relative PATH entries must never become the quota reader.
        let program_files =
            std::env::var_os("ProgramW6432").or_else(|| std::env::var_os("ProgramFiles"))?;
        let windows_apps = PathBuf::from(program_files).join("WindowsApps");
        let search = std::env::var_os("PATH")?;
        for dir in std::env::split_paths(&search) {
            let Some(package) = dir.parent().and_then(Path::parent) else {
                continue;
            };
            let Some(name) = package.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            if package.parent() == Some(windows_apps.as_path())
                && name.starts_with("OpenAI.Codex_")
                && name.ends_with("__2p2nqsd0c76g0")
                && dir == package.join("app").join("resources")
            {
                let path = dir.join("codex.exe");
                if path.is_file() {
                    return Some(path);
                }
            }
        }
    }
    None
}

pub(super) fn bundled() -> Option<PathBuf> {
    static PATH: OnceLock<Option<PathBuf>> = OnceLock::new();
    PATH.get_or_init(|| {
        let exe = std::env::current_exe().ok()?;
        let binary = exe
            .parent()?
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

pub(super) fn profiles_root() -> Option<PathBuf> {
    Some(crate::dirs::data()?.join("quota-accounts"))
}

pub(super) const MAX_ACCOUNTS: usize = 16;
pub(super) const IDENTITY_FILE: &str = "account";

pub(super) fn profiles(root: &Path) -> Vec<(PathBuf, String)> {
    let mut profiles: Vec<_> = fs::read_dir(root)
        .into_iter()
        .flatten()
        .filter_map(|entry| {
            let entry = entry.ok()?;
            let name = entry.file_name();
            let id = name.to_str()?;
            if id.len() != 32
                || !id.bytes().all(|byte| byte.is_ascii_hexdigit())
                || !entry.file_type().ok()?.is_dir()
            {
                return None;
            }
            let path = entry.path();
            let marker = path.join(IDENTITY_FILE);
            if !fs::symlink_metadata(&marker)
                .is_ok_and(|value| value.is_file() && value.len() <= 254)
            {
                return None;
            }
            let label = profile_label(&fs::read_to_string(marker).ok()?)?;
            Some((path, label))
        })
        .take(MAX_ACCOUNTS)
        .collect();
    profiles.sort_by(|left, right| left.1.cmp(&right.1).then_with(|| left.0.cmp(&right.0)));
    profiles
}

pub(super) fn register_account(
    binary: &Path,
    profile: &Path,
    open_url: impl FnOnce(String),
) -> Option<String> {
    let mut rpc = launch(binary, Some(profile))?;
    let deadline = Instant::now() + TIMEOUT;
    send_frame(
        &mut rpc.stdin,
        json!({
            "id": 4, "method": "account/login/start",
            "params": { "type": "chatgpt" }
        }),
    )?;
    let login = result(&rpc.frames, 4, deadline)?;
    let id = login["loginId"].as_str()?;
    let url = login["authUrl"].as_str()?;
    if !["https://auth.openai.com/", "https://chatgpt.com/"]
        .iter()
        .any(|origin| url.starts_with(origin))
    {
        return None;
    }
    open_url(url.to_owned());
    let deadline = Instant::now() + Duration::from_secs(240);
    loop {
        let frame = rpc
            .frames
            .recv_timeout(deadline.checked_duration_since(Instant::now())?)
            .ok()?;
        if frame["method"].as_str() == Some("account/login/completed")
            && frame["params"]["loginId"].as_str() == Some(id)
        {
            if frame["params"]["success"].as_bool() != Some(true) {
                return None;
            }
            return rpc.account(Instant::now() + TIMEOUT);
        }
    }
}

pub(super) fn forget_account(binary: &Path, profile: &Path) -> Option<()> {
    let _guard = PROFILE_IO.lock().ok()?;
    let mut rpc = launch(binary, Some(profile))?;
    send_frame(
        &mut rpc.stdin,
        json!({ "id": 5, "method": "account/logout" }),
    )?;
    result(&rpc.frames, 5, Instant::now() + TIMEOUT)?;
    fs::remove_file(profile.join(IDENTITY_FILE)).ok()
}

struct AppServer(Child);

impl Drop for AppServer {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

struct Rpc {
    _server: AppServer,
    stdin: ChildStdin,
    frames: Receiver<Value>,
}

fn launch(binary: &Path, profile: Option<&Path>) -> Option<Rpc> {
    let mut command = Command::new(binary);
    if profile.is_none() {
        command.arg("app-server");
    }
    command
        .args([
            "--listen",
            "stdio://",
            "-c",
            "check_for_update_on_startup=false",
            "-c",
            "analytics.enabled=false",
        ])
        .current_dir(std::env::home_dir()?)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    for (name, _) in std::env::vars_os() {
        let upper = name.to_string_lossy().to_ascii_uppercase();
        if upper.starts_with("OPENCODE_")
            || upper.starts_with("ARC_")
            || upper.starts_with("OPENAI_")
            || upper.starts_with("CHATGPT_")
            || (upper.starts_with("CODEX_") && upper != "CODEX_HOME")
        {
            command.env_remove(name);
        }
    }
    if let Some(profile) = profile {
        command
            .current_dir(profile)
            .env("CODEX_HOME", profile)
            .args([
                "--forced-login-method",
                "chatgpt",
                "-c",
                "cli_auth_credentials_store=\"keyring\"",
            ]);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let mut server = AppServer(command.spawn().ok()?);
    let mut stdin = server.0.stdin.take()?;
    let mut stdout = BufReader::new(server.0.stdout.take()?);
    let (send, receive) = mpsc::sync_channel(8);
    std::thread::Builder::new()
        .name("arc-codex-quotas".into())
        .spawn(move || {
            let mut line = Vec::new();
            loop {
                line.clear();
                let count = (&mut stdout)
                    .take(MAX_FRAME + 1)
                    .read_until(b'\n', &mut line);
                if !matches!(count, Ok(n) if n > 0 && n as u64 <= MAX_FRAME) {
                    break;
                }
                if let Ok(frame) = serde_json::from_slice::<Value>(&line)
                    && (frame.get("id").is_some()
                        || frame["method"].as_str() == Some("account/login/completed"))
                    && send.send(frame).is_err()
                {
                    break;
                }
            }
        })
        .ok()?;

    let deadline = Instant::now() + TIMEOUT;
    send_frame(
        &mut stdin,
        json!({
            "id": 1, "method": "initialize",
            "params": { "clientInfo": { "name": "nothing-arc", "title": "ARC", "version": env!("CARGO_PKG_VERSION") } }
        }),
    )?;
    result(&receive, 1, deadline)?;
    send_frame(&mut stdin, json!({ "method": "initialized", "params": {} }))?;
    Some(Rpc {
        _server: server,
        stdin,
        frames: receive,
    })
}

impl Rpc {
    fn account(&mut self, deadline: Instant) -> Option<String> {
        send_frame(
            &mut self.stdin,
            json!({
                "id": 2, "method": "account/read", "params": { "refreshToken": false }
            }),
        )?;
        let value = result(&self.frames, 2, deadline)?;
        let account = value.get("account")?;
        if account["type"].as_str()? != "chatgpt" {
            return None;
        }
        profile_label(account["email"].as_str()?)
    }
}

fn profile_label(email: &str) -> Option<String> {
    let email = email.trim();
    (!email.is_empty() && email.len() <= 254 && !email.chars().any(char::is_control))
        .then(|| email.to_owned())
}

fn read_limits(binary: &Path, profile: Option<&Path>) -> Option<Snapshot> {
    let mut rpc = launch(binary, profile)?;
    let deadline = Instant::now() + TIMEOUT;
    let email = rpc.account(deadline)?;
    send_frame(
        &mut rpc.stdin,
        json!({
            "id": 3, "method": "account/rateLimits/read",
            "params": { "excludeResetCreditDetails": true }
        }),
    )?;
    let limits = result(&rpc.frames, 3, deadline)?;
    let bucket = limits["rateLimitsByLimitId"].get("codex").or_else(|| {
        let fallback = limits.get("rateLimits")?;
        matches!(fallback["limitId"].as_str(), None | Some("codex")).then_some(fallback)
    })?;
    let mut windows: Vec<_> = ["primary", "secondary"]
        .into_iter()
        .filter_map(|key| {
            let source = bucket.get(key)?;
            let minutes = u32::try_from(source["windowDurationMins"].as_u64()?).ok()?;
            if !matches!(minutes, 300 | 10080) {
                return None;
            }
            let used = source["usedPercent"].as_f64()?;
            let remaining = (100.0 - used).clamp(0.0, 100.0).round() as u8;
            let reset = source["resetsAt"]
                .as_i64()
                .filter(|seconds| (1..=253_402_300_799).contains(seconds))
                .map(|seconds| seconds * 1_000);
            Some(Window {
                minutes,
                remaining,
                reset,
            })
        })
        .collect();
    windows.sort_by_key(|window| window.minutes);
    windows.dedup_by_key(|window| window.minutes);
    (!windows.is_empty()).then(|| Snapshot {
        account: email,
        windows,
        observed_at: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as i64,
        profile: None,
        stale: false,
    })
}

fn send_frame(stdin: &mut ChildStdin, frame: Value) -> Option<()> {
    serde_json::to_writer(&mut *stdin, &frame).ok()?;
    stdin.write_all(b"\n").ok()?;
    stdin.flush().ok()
}

fn result(receive: &Receiver<Value>, id: u64, deadline: Instant) -> Option<Value> {
    loop {
        let frame = receive
            .recv_timeout(deadline.checked_duration_since(Instant::now())?)
            .ok()?;
        if frame["id"].as_u64() == Some(id) {
            return frame.get("result").cloned();
        }
    }
}

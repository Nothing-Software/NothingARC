//! Read the signed-in Codex profile via its documented stdio App Server protocol.

use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

use super::super::{Content, PANEL, Panel};
use super::profile::{self, Account, Identity, Profile};
use super::{Snapshot, State, Window};
use crate::App;

const TIMEOUT: Duration = Duration::from_secs(12);
const REFRESH_INTERVAL: Duration = Duration::from_secs(60);
const MAX_FRAME: u64 = 256 * 1024;
static NEXT_REQUEST: AtomicU64 = AtomicU64::new(1);
static PROFILE_IO: Mutex<()> = Mutex::new(());

enum Update {
    All(Vec<Snapshot>),
    One(Profile, Snapshot),
}

enum Event {
    Start(u64),
    Finished(u64, Option<Update>),
}

fn step(state: &mut State, event: Event) -> bool {
    match event {
        Event::Start(request) => {
            if matches!(state, State::Loading { .. }) {
                return false;
            }
            let previous = match std::mem::replace(state, State::Unavailable) {
                State::Ready { snapshot, .. } => Some(snapshot),
                State::Failed { previous, .. } => previous,
                _ => None,
            };
            *state = State::Loading { request, previous };
        }
        Event::Finished(request, update) => {
            let State::Loading {
                request: current,
                previous,
            } = state
            else {
                return false;
            };
            if request != *current {
                return false;
            }
            *state = match update {
                Some(Update::All(mut snapshot)) => {
                    for item in &mut snapshot {
                        if let Some(old) = previous
                            .iter()
                            .flatten()
                            .find(|old| old.profile == item.profile)
                        {
                            item.keep_last(old);
                        }
                    }
                    State::Ready { request, snapshot }
                }
                Some(Update::One(target, mut item)) => {
                    let mut snapshot = previous.take().unwrap_or_default();
                    if let Some(slot) = snapshot
                        .iter_mut()
                        .find(|old| old.profile.as_ref() == Some(&target))
                    {
                        item.keep_last(slot);
                        *slot = item;
                    }
                    State::Ready { request, snapshot }
                }
                None => State::Failed {
                    request,
                    previous: previous.take(),
                },
            };
        }
    }
    true
}

impl Snapshot {
    fn keep_last(&mut self, old: &Self) {
        if self.stale && self.profile == old.profile && self.account == old.account {
            self.windows.clone_from(&old.windows);
            self.observed_at = old.observed_at;
        }
    }
}

pub(in super::super) fn refresh(app: &mut App) {
    start(app, None);
}

pub(super) fn start(app: &mut App, target: Option<Profile>) {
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
    let Some(binary) = executable() else {
        return;
    };
    let request = NEXT_REQUEST.fetch_add(1, Ordering::Relaxed);
    if !step(state, Event::Start(request)) {
        return;
    }
    app.job_after(Duration::ZERO, move |_| {
        let result = if let Some(profile) = target {
            PROFILE_IO.lock().ok().and_then(|_guard| {
                profile.current().then(|| {
                    let item = profile_limits(&binary, &profile);
                    Update::One(profile, item)
                })
            })
        } else if crate::servers::sidecar::bundled_codex().as_ref() == Some(&binary) {
            profiles_root().and_then(|root| read_profiles(&binary, &root)).map(Update::All)
        } else {
            read_limits(&binary, None).map(|snapshot| Update::All(vec![snapshot]))
        };
        Box::new(move |app: &mut App, _: &mut rune::Tx| {
            let Panel::Open {
                content: Content::Live(state),
                ..
            } = app.kernel.slots.get_mut(&PANEL)
            else {
                return;
            };
            if !step(state, Event::Finished(request, result)) {
                return;
            }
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
    let profiles = profile::list(root);
    let mut results = Vec::with_capacity(profiles.len());
    for pair in profiles.chunks(2) {
        std::thread::scope(|scope| {
            let second = pair
                .get(1)
                .map(|profile| scope.spawn(move || profile_limits(binary, profile)));
            results.push(profile_limits(binary, &pair[0]));
            if let Some(second) = second {
                results.push(second.join().expect("quota read worker panicked"));
            }
        });
    }
    Some(results)
}

fn profile_limits(binary: &Path, saved: &Profile) -> Snapshot {
    let mut profile = saved.clone();
    if let Some(mut snapshot) = read_limits(binary, Some(&mut profile)) {
        snapshot.profile = Some(profile);
        return snapshot;
    }
    Snapshot {
        account: profile.email().to_owned(),
        windows: Vec::new(),
        observed_at: 0,
        profile: Some(profile),
        stale: true,
    }
}

fn executable() -> Option<PathBuf> {
    if let Some(binary) = crate::servers::sidecar::bundled_codex() {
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

pub(super) fn profiles_root() -> Option<PathBuf> {
    Some(crate::dirs::data()?.join("quota-accounts"))
}

pub(super) fn register_account(
    binary: &Path,
    profile: &Path,
    open_url: impl FnOnce(String),
) -> Option<Account> {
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
            let deadline = Instant::now() + TIMEOUT;
            let email = rpc.account(deadline)?;
            return rpc.identity(email, deadline);
        }
    }
}

pub(super) fn save_account(
    binary: &Path,
    root: &Path,
    target: Option<&Profile>,
    home: &Path,
    account: Option<Account>,
) -> Option<()> {
    let _guard = PROFILE_IO.lock().ok()?;
    if account
        .and_then(|account| profile::commit(root, target, home, account))
        .is_none()
    {
        let _ = logout(binary, home);
        return None;
    }
    if let Some(previous) = target {
        let _ = logout(binary, &previous.home());
    }
    Some(())
}

pub(super) fn forget_account(binary: &Path, profile: &Profile) -> Option<()> {
    let _guard = PROFILE_IO.lock().ok()?;
    profile.current().then_some(())?;
    logout(binary, &profile.home())?;
    profile.remove()
}

fn logout(binary: &Path, profile: &Path) -> Option<()> {
    let mut rpc = launch(binary, Some(profile))?;
    send_frame(
        &mut rpc.stdin,
        json!({ "id": 5, "method": "account/logout" }),
    )?;
    result(&rpc.frames, 5, Instant::now() + TIMEOUT)?;
    Some(())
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
            "params": { "capabilities": { "experimentalApi": profile.is_some() }, "clientInfo": { "name": "nothing-arc", "title": "ARC", "version": env!("CARGO_PKG_VERSION") } }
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
        profile::label(account["email"].as_str()?)
    }

    fn identity(&mut self, email: String, deadline: Instant) -> Option<Account> {
        send_frame(
            &mut self.stdin,
            json!({
                "id": 6, "method": "accountSession/list",
                "params": { "refreshWorkspaceMetadata": false }
            }),
        )?;
        let result = result(&self.frames, 6, deadline)?;
        let session = result["sessions"]
            .as_array()?
            .iter()
            .find(|s| s["isActive"] == true)?;
        Some(Account {
            email,
            identity: Identity {
                user: profile::label(session["userId"].as_str()?)?,
                workspace: profile::label(session["selectedWorkspaceAccountId"].as_str()?)?,
            },
        })
    }
}

fn read_limits(binary: &Path, profile: Option<&mut Profile>) -> Option<Snapshot> {
    let home = profile.as_ref().map(|profile| profile.home());
    let mut rpc = launch(binary, home.as_deref())?;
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
    if let Some(profile) = profile {
        let account = rpc.identity(email.clone(), deadline)?;
        if limits["accountId"].as_str()? != account.identity.workspace || !profile.verify(&account)
        {
            return None;
        }
    }
    let bucket = limits["rateLimitsByLimitId"].get("codex").or_else(|| {
        let fallback = limits.get("rateLimits")?;
        matches!(fallback["limitId"].as_str(), None | Some("codex")).then_some(fallback)
    })?;
    let mut windows: Vec<_> = ["primary", "secondary"]
        .into_iter()
        .filter_map(|key| {
            let source = bucket.get(key)?;
            let minutes = u32::try_from(source["windowDurationMins"].as_u64()?).ok()?;
            if minutes == 0 {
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

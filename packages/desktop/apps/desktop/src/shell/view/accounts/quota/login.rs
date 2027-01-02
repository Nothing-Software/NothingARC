use opencode_kernel::Slot;
use rune::{El, Tx, text};

use super::super::{Content, PANEL, Panel, action, copy};
use super::profile::{self, Profile};
use super::{State, codex};
use crate::App;
use crate::palette::Pal;
use crate::view::UI_SMALL;

pub(in super::super) static LOGIN: Slot<Login> = Slot::new();

#[derive(Default)]
pub(in super::super) enum Login {
    #[default]
    Idle,
    Connecting,
    Disconnecting,
    ConnectionFailed,
    DisconnectionFailed,
}

fn busy(app: &App) -> bool {
    matches!(
        app.kernel.slots.get(&LOGIN),
        Login::Connecting | Login::Disconnecting
    )
}

pub(super) fn button(app: &App, p: &Pal) -> El {
    let button = action(
        p,
        "arc-plan-connect",
        copy("Connect for limits", "Подключить для лимитов"),
    );
    if busy(app) {
        return button.disabled(true).opacity(0.55);
    }
    button.on_press(|app: &mut App| connect(app, None))
}

pub(super) fn reconnect_button(app: &App, p: &Pal, profile: &Profile) -> El {
    let button = action(
        p,
        "arc-plan-reconnect",
        copy("Sign in again", "Войти снова"),
    )
    .key(format!("arc-plan-reconnect-{}", profile.id()));
    if busy(app) {
        return button.disabled(true).opacity(0.55);
    }
    let profile = profile.clone();
    button.on_press(move |app: &mut App| connect(app, Some(profile.clone())))
}

pub(super) fn disconnect_button(app: &App, p: &Pal, profile: &Profile) -> El {
    let button = action(p, "arc-plan-disconnect", copy("Disconnect", "Отключить"))
        .key(format!("arc-plan-disconnect-{}", profile.id()));
    if busy(app) {
        return button.disabled(true).opacity(0.55);
    }
    let profile = profile.to_owned();
    button.on_press(move |app: &mut App| disconnect(app, profile.clone()))
}

pub(super) fn status(app: &App, p: &Pal) -> Option<El> {
    let message = match app.kernel.slots.get(&LOGIN) {
        Login::Idle => return None,
        Login::Connecting => copy(
            "Finish signing in in your browser.",
            "Завершите вход в браузере.",
        ),
        Login::Disconnecting => copy("Disconnecting…", "Отключение…"),
        Login::ConnectionFailed => copy(
            "Could not connect. Check the account, workspace and duplicate connections.",
            "Не удалось подключить. Проверьте аккаунт, рабочее пространство и дубликаты.",
        ),
        Login::DisconnectionFailed => copy(
            "Could not disconnect the account.",
            "Не удалось отключить аккаунт.",
        ),
    };
    Some(text(message).font(UI_SMALL).color(p.muted))
}

fn connect(app: &mut App, target: Option<Profile>) {
    if busy(app) || crate::headless() || !app.can_write() {
        return;
    }
    let (Some(binary), Some(root)) = (crate::servers::sidecar::bundled_codex(), codex::profiles_root()) else {
        return;
    };
    *app.kernel.slots.get_mut(&LOGIN) = Login::Connecting;
    let deliver = app.deliverer();
    let job = std::thread::Builder::new()
        .name("arc-quota-login".into())
        .spawn(move || {
            let success = (|| {
                let parent = match &target {
                    Some(previous) if previous.current() && previous.identity().is_some() => {
                        &previous.directory
                    }
                    None if profile::list(&root).len() < profile::MAX_ACCOUNTS => &root,
                    _ => return None,
                };
                let home = profile::create(parent)?;
                let account = codex::register_account(&binary, &home, |url| {
                    deliver(Box::new(move |_: &mut App, tx: &mut Tx| {
                        crate::open_in::open_external(tx, &url);
                    }));
                });
                codex::save_account(&binary, &root, target.as_ref(), &home, account)
            })()
            .is_some();
            deliver(Box::new(move |app: &mut App, _: &mut Tx| {
                complete(app, success, Login::ConnectionFailed);
            }));
        });
    if job.is_err() {
        *app.kernel.slots.get_mut(&LOGIN) = Login::ConnectionFailed;
    }
}

fn disconnect(app: &mut App, profile: Profile) {
    if busy(app) || !app.can_write() {
        return;
    }
    let (Some(binary), Some(root)) = (crate::servers::sidecar::bundled_codex(), codex::profiles_root()) else {
        return;
    };
    if profile.directory.parent() != Some(root.as_path()) {
        return;
    }
    *app.kernel.slots.get_mut(&LOGIN) = Login::Disconnecting;
    let deliver = app.deliverer();
    let job = std::thread::Builder::new()
        .name("arc-quota-logout".into())
        .spawn(move || {
            let success = codex::forget_account(&binary, &profile).is_some();
            deliver(Box::new(move |app: &mut App, _: &mut Tx| {
                complete(app, success, Login::DisconnectionFailed);
            }));
        });
    if job.is_err() {
        *app.kernel.slots.get_mut(&LOGIN) = Login::DisconnectionFailed;
    }
}

fn complete(app: &mut App, success: bool, failure: Login) {
    *app.kernel.slots.get_mut(&LOGIN) = if success { Login::Idle } else { failure };
    if success {
        if let Panel::Open {
            content: Content::Live(state),
            ..
        } = app.kernel.slots.get_mut(&PANEL)
        {
            // Invalidate a read begun before the account list changed.
            *state = State::Unavailable;
        }
        codex::refresh(app);
    }
}

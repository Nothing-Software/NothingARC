use rune::El;

use crate::palette::Pal;
#[cfg(not(target_arch = "wasm32"))]
use opencode_ui::style::CONTROL_RADIUS;
#[cfg(not(target_arch = "wasm32"))]
use rune::{col, row, spacer, text};

#[cfg(not(target_arch = "wasm32"))]
use super::{action, copy, quota_bar};
#[cfg(not(target_arch = "wasm32"))]
use crate::view::{UI_MED, UI_SMALL};

#[cfg(not(target_arch = "wasm32"))]
mod codex;
#[cfg(not(target_arch = "wasm32"))]
mod cache;
#[cfg(not(target_arch = "wasm32"))]
pub(super) mod chat;
#[cfg(not(target_arch = "wasm32"))]
mod schedule;
#[cfg(not(target_arch = "wasm32"))]
pub(super) use codex::refresh;
#[cfg(not(target_arch = "wasm32"))]
mod login;
#[cfg(not(target_arch = "wasm32"))]
mod profile;
#[cfg(not(target_arch = "wasm32"))]
pub(super) use login::LOGIN;

pub(super) enum State {
    Unavailable,
    #[cfg(not(target_arch = "wasm32"))]
    Loading {
        request: u64,
        previous: Option<Vec<Snapshot>>,
    },
    #[cfg(not(target_arch = "wasm32"))]
    Ready {
        request: u64,
        snapshot: Vec<Snapshot>,
    },
    #[cfg(not(target_arch = "wasm32"))]
    Failed {
        request: u64,
        previous: Option<Vec<Snapshot>>,
    },
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) struct Snapshot {
    account: String,
    windows: Vec<Window>,
    observed_at: i64,
    profile: Option<profile::Profile>,
    stale: bool,
}

#[cfg(not(target_arch = "wasm32"))]
impl Snapshot {
    pub(super) fn observed_at(&self) -> i64 {
        self.observed_at
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone)]
struct Window {
    minutes: u32,
    remaining: u8,
    reset: Option<i64>,
}

#[cfg(target_arch = "wasm32")]
pub(super) fn view(_: &crate::App, _: &Pal, _: &State, _: f32) -> Option<El> {
    None
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn view(app: &crate::App, p: &Pal, state: &State, width: f32) -> Option<El> {
    let managed = crate::servers::sidecar::bundled_codex().is_some()
        && app
            .live_server_ref()
            .is_some_and(|server| server.is_local());
    let (snapshot, status) = match state {
        State::Unavailable if !managed => return None,
        State::Unavailable => (None, None),
        State::Loading { previous, .. } => (
            previous.as_ref(),
            Some(copy("Updating limits…", "Обновление лимитов…")),
        ),
        State::Failed {
            previous: Some(previous),
            ..
        } => (
            Some(previous),
            Some(copy(
                "Update failed · showing last values",
                "Ошибка обновления · показаны последние данные",
            )),
        ),
        State::Failed { previous: None, .. } => (
            None,
            Some(copy(
                "Could not read ChatGPT plan limits.",
                "Не удалось получить лимиты тарифа ChatGPT.",
            )),
        ),
        State::Ready { snapshot, .. } => (Some(snapshot), None),
    };
    let body = snapshot
        .filter(|snapshots| !snapshots.is_empty())
        .map(|snapshots| {
            let rows = col()
                .w_full()
                .gap(10.0)
                .children(snapshots.iter().map(|snapshot| {
                    account(
                        app,
                        p,
                        snapshot,
                        width,
                        matches!(state, State::Loading { .. }),
                    )
                }));
            session_view::scroller::scroller("arc-plan-accounts-scroll").build::<crate::App>(
                p,
                col().w_full().max_h(220.0).min_h(0.0),
                rows,
            )
        });
    let empty = managed && snapshot.is_some_and(Vec::is_empty);
    let legacy_only = super::live::integration(app).is_some_and(|entry| {
        entry.connections.iter().any(super::live::is_sharing)
            && !entry.connections.iter().any(super::live::is_codex)
    });
    if managed
        && snapshot.is_none_or(Vec::is_empty)
        && !legacy_only
        && login::status(app, p).is_none()
    {
        return None;
    }
    let refresh = action(p, "arc-codex-quota-refresh", copy("Refresh", "Обновить"));
    let refresh = if matches!(state, State::Loading { .. }) {
        refresh.disabled(true).opacity(0.55)
    } else {
        refresh.on_press(|app: &mut crate::App| codex::refresh(app))
    };
    Some(
        col()
            .key("arc-codex-quota")
            .w_full()
            .gap(6.0)
            .padding(8.0)
            .radius(CONTROL_RADIUS)
            .border(1.0, p.border)
            .fill(p.layer2)
            .child(
                text(copy("Shared ChatGPT plan limits", "Общие лимиты ChatGPT"))
                    .font(UI_MED)
                    .color(p.text),
            )
            .child(
                row()
                    .w_full()
                    .gap(6.0)
                    .center_y()
                    .child(refresh)
                    .children(managed.then(|| login::button(app, p))),
            )
            .children(managed.then(|| login::status(app, p)).flatten())
            .children(body)
            .children(empty.then(|| {
                text(copy(
                    "Connect a ChatGPT account to read its plan limits.",
                    "Подключите аккаунт ChatGPT, чтобы видеть его лимиты.",
                ))
                .font(UI_SMALL)
                .color(p.muted)
            }))
            .children(status.map(|message| text(message).font(UI_SMALL).color(p.muted))),
    )
}

#[cfg(not(target_arch = "wasm32"))]
fn account(app: &crate::App, p: &Pal, snapshot: &Snapshot, width: f32, loading: bool) -> El {
    let updated = (!snapshot.windows.is_empty()).then(|| {
        let updated = opencode_i18n::date::format(
            opencode_i18n::date::Style::Time,
            opencode_ui::style::moment(rune::LocalTime::at(snapshot.observed_at)),
        );
        let label = if snapshot.stale {
            copy(
                "Update failed · last values from",
                "Ошибка обновления · данные на",
            )
        } else {
            copy("Last updated", "Обновлено")
        };
        text(format!("{label} {updated}"))
            .font(UI_SMALL)
            .color(p.muted)
    });
    let label = snapshot
        .profile
        .as_ref()
        .map(profile::Profile::id)
        .map_or_else(
            || snapshot.account.clone(),
            |id| format!("{} · {}", snapshot.account, &id[..6]),
        );
    let actions = snapshot.profile.as_ref().map(|profile| {
        let button = action(p, "arc-plan-update", copy("Refresh", "Обновить"))
            .key(format!("arc-plan-update-{}", profile.id()));
        let update = if loading {
            button.disabled(true).opacity(0.55)
        } else {
            let profile = profile.clone();
            button.on_press(move |app: &mut crate::App| codex::start(app, Some(profile.clone())))
        };
        let buttons = if width >= 360.0 {
            row().center_y()
        } else {
            col()
        };
        buttons
            .gap(6.0)
            .child(update)
            .children(
                profile
                    .identity()
                    .map(|_| login::reconnect_button(app, p, profile)),
            )
            .child(login::disconnect_button(app, p, profile))
    });
    let label = text(label).font(UI_SMALL).color(p.text).min_w(0.0).shrink();
    let header = if width >= 560.0 {
        row()
            .w_full()
            .gap(6.0)
            .center_y()
            .child(label)
            .child(spacer())
            .children(actions)
    } else {
        col().w_full().gap(4.0).child(label).children(actions)
    };
    col()
        .w_full()
        .gap(6.0)
        .child(header)
        .children(
            snapshot
                .windows
                .iter()
                .map(|window| window_view(p, window, width)),
        )
        .children(updated)
        .children(snapshot.windows.is_empty().then(|| {
            text(copy("Limits unavailable", "Лимиты недоступны"))
                .font(UI_SMALL)
                .color(p.muted)
        }))
}

#[cfg(not(target_arch = "wasm32"))]
fn window_view(p: &Pal, window: &Window, width: f32) -> El {
    let duration;
    let label = match window.minutes {
        300 => copy("5 hr", "5 ч"),
        10080 => copy("Weekly", "Неделя"),
        1440 => copy("Daily", "Сутки"),
        minutes => {
            duration = if minutes % 1440 == 0 {
                format!("{} {}", minutes / 1440, copy("d", "д"))
            } else if minutes % 60 == 0 {
                format!("{} {}", minutes / 60, copy("hr", "ч"))
            } else {
                format!("{} {}", minutes, copy("min", "мин"))
            };
            &duration
        }
    };
    let bar = quota_bar(p, label, window.remaining);
    let date = window.reset.map(|ms| {
        let at = opencode_ui::style::moment(rune::LocalTime::at(ms));
        opencode_i18n::date::format(opencode_i18n::date::Style::DateTime, at)
    });
    let reset = text(match date {
        Some(date) => format!("{} {date}", copy("Resets", "Сброс")),
        None => copy("Reset time unavailable", "Время сброса недоступно").to_owned(),
    })
    .font(UI_SMALL)
    .color(p.muted);
    if width >= 480.0 {
        row()
            .w_full()
            .gap(10.0)
            .center_y()
            .child(bar.grow(1.0))
            .child(reset.w(176.0))
    } else {
        col().w_full().gap(3.0).child(bar).child(reset)
    }
}

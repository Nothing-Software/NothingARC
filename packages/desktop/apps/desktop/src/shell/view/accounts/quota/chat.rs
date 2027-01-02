//! Native account effects. Only display data and credential IDs reach Rune.
use std::time::Duration;

use opencode_kernel::Slot;
use opencode_kit::client::ArcAccount;
use rune::{El, Tx, col, row, spacer, text};

use super::super::{Content, PANEL, Panel, live};
use super::schedule::{Batch, Event, Inventory, Job, Selection, State, step};
use super::{Window, action, cache, copy};
use crate::App;
use crate::palette::Pal;
use crate::view::UI_SMALL;

pub(in super::super) static LIMITS: Slot<Batch> = Slot::new();

fn plan_name(plan: Option<&str>) -> &str {
    match plan {
        Some("plus") => "Plus",
        Some("pro") => "Pro",
        Some("free") => "Free",
        Some("business") => "Business",
        Some("team") => "Team",
        Some("enterprise") => "Enterprise",
        Some(name) => name,
        None => "Codex",
    }
}

pub(in super::super) fn plan<'a>(app: &'a App, id: &str) -> &'a str {
    let batch = app.kernel.slots.get(&LIMITS);
    plan_name(
        batch
            .accounts
            .get(id)
            .and_then(|card| card.last.as_ref()?.plan.as_deref()),
    )
}

pub(in super::super) fn pinned(app: &App, session: &str, account: &str) -> Option<bool> {
    let batch = app.kernel.slots.get(&LIMITS);
    if batch.session.as_deref() != Some(session) {
        return None;
    }
    match &batch.selection {
        Selection::Fixed(id) => Some(id == account),
        Selection::Primary(_) | Selection::Auto(_) | Selection::Missing => Some(false),
        Selection::Loading | Selection::Failed => None,
    }
}

pub(in super::super) fn active(app: &App, account: &str) -> bool {
    let batch = app.kernel.slots.get(&LIMITS);
    batch.session.as_deref() == app.active_session_id()
        && batch.selection.account() == Some(account)
}

pub(in super::super) fn failed(app: &App, account: &str) -> bool {
    let batch = app.kernel.slots.get(&LIMITS);
    batch
        .accounts
        .get(account)
        .is_some_and(|card| matches!(card.state, State::Failed(_)))
}

pub(in super::super) fn notice(app: &App, p: &Pal) -> Option<El> {
    let batch = app.kernel.slots.get(&LIMITS);
    if !local(app) || batch.session.as_deref() != app.active_session_id() {
        return None;
    }
    let message = match batch.selection {
        Selection::Auto(ref id) => {
            let label = id.as_ref().and_then(|id| {
                live::integration(app)?
                    .connections
                    .iter()
                    .find(|item| &item.id == id)
            });
            let note = match label {
                Some(account) => format!(
                    "{} · {}",
                    copy("Auto · Last choice", "Авто · Последний выбор"),
                    account.label
                ),
                None => copy(
                    "Auto · ARC will check model access and quota",
                    "Авто · ARC проверит модель и квоту перед отправкой",
                )
                .to_owned(),
            };
            return Some(text(note).font(UI_SMALL).color(p.muted).wrap().w_full());
        }
        Selection::Missing => copy(
            "The fixed account is missing. Choose another account for this chat.",
            "Закреплённый аккаунт отсутствует. Выберите другой для этого чата.",
        ),
        Selection::Failed => copy(
            "Couldn't verify the account selection.",
            "Не удалось проверить выбор аккаунта.",
        ),
        _ => return None,
    };
    Some(
        row()
            .w_full()
            .center_y()
            .gap(6.0)
            .child(
                text(message)
                    .font(UI_SMALL)
                    .color(p.warning)
                    .wrap()
                    .shrink()
                    .min_w(0.0),
            )
            .child(spacer())
            .child(action(p, "arc-check-accounts", copy("Retry", "Повторить")).on_press(refresh)),
    )
}

fn open(app: &App) -> bool {
    matches!(
        app.kernel.slots.untracked(&PANEL),
        Panel::Open {
            content: Content::Live(_),
            ..
        }
    )
}

fn local(app: &App) -> bool {
    app.live_server_ref()
        .is_some_and(|server| server.is_local())
}

pub(crate) fn refresh(app: &mut App) {
    discover(app, None);
}

pub(crate) fn discover(app: &mut App, changed: Option<&str>) {
    if !local(app) {
        return;
    }
    dispatch(
        app,
        Event::Discover(
            app.active_session_id().map(str::to_owned),
            changed.map(str::to_owned),
        ),
    );
}

pub(in super::super) fn navigation(app: &mut App) {
    if open(app)
        && local(app)
        && app.kernel.slots.untracked(&LIMITS).session.as_deref() != app.active_session_id()
    {
        refresh(app);
    }
}

pub(in super::super) fn close(app: &mut App) {
    dispatch(app, Event::Close);
}

pub(crate) fn started(app: &mut App, session: &str, credential: Option<&str>) {
    if !local(app) || session.is_empty() {
        return;
    }
    let batch = app.kernel.slots.get_mut(&LIMITS);
    if let Some(id) = credential {
        batch.running.insert(session.to_owned(), id.to_owned());
    } else {
        batch.running.remove(session);
    }
}

pub(crate) fn finished(app: &mut App, session: &str) {
    if let Some(id) = app.kernel.slots.get_mut(&LIMITS).running.remove(session) {
        dispatch(app, Event::Used(id));
    }
}

fn dispatch(app: &mut App, event: Event) {
    if !local(app) {
        return;
    }
    let now = crate::wall_ms();
    let visible = open(app);
    let jobs = step(app.kernel.slots.get_mut(&LIMITS), event, visible, now);
    for job in jobs {
        match job {
            Job::List(request, session) => {
                let known = app
                    .kernel
                    .slots
                    .get(&LIMITS)
                    .accounts
                    .keys()
                    .cloned()
                    .collect::<std::collections::HashSet<_>>();
                app.job_async(move |client| async move {
                    let entry = client.integration(live::OPENAI, None).await.ok();
                    // A failed read is not consent to follow the primary account.
                    let pin = match session {
                        Some(chat) => client.arc_account(&chat).await,
                        None => Ok(ArcAccount::Primary),
                    };
                    let result = entry.map(|entry| {
                        let selection = match pin {
                            Ok(ArcAccount::Fixed(id))
                                if entry
                                    .connections
                                    .iter()
                                    .any(|item| item.id == id && live::is_account(item)) =>
                            {
                                Selection::Fixed(id)
                            }
                            Ok(ArcAccount::Fixed(_)) => Selection::Missing,
                            Ok(ArcAccount::Auto(id)) => Selection::Auto(id),
                            Ok(ArcAccount::Primary) => Selection::Primary(
                                entry
                                    .connections
                                    .first()
                                    .filter(|item| live::is_account(item))
                                    .map(|item| item.id.clone()),
                            ),
                            Err(_) => Selection::Failed,
                        };
                        let accounts = entry
                            .connections
                            .into_iter()
                            .filter(|item| live::is_account(item) && live::is_codex(item))
                            .map(|item| {
                                let cached = if known.contains(&item.id) {
                                    None
                                } else {
                                    cache::load(&item.id)
                                };
                                (item.id, item.status.is_some(), cached)
                            })
                            .collect();
                        Inventory {
                            selection,
                            accounts,
                        }
                    });
                    Box::new(move |app: &mut App, _: &mut Tx| {
                        dispatch(app, Event::Listed(request, result))
                    }) as crate::jobs::Apply
                });
            }
            Job::Read(request, id) => app.job_async(move |client| async move {
                let limits = client.codex_limits(&id).await;
                Box::new(move |app: &mut App, _: &mut Tx| {
                    dispatch(app, Event::Read(request, id, limits))
                }) as crate::jobs::Apply
            }),
            Job::Schedule(at) => app.job_after(
                Duration::from_millis(at.saturating_sub(now).max(1) as u64),
                move |_| Box::new(move |app: &mut App, _: &mut Tx| dispatch(app, Event::Timer(at))),
            ),
            Job::Store(data) => app.job_after(Duration::ZERO, move |_| {
                let _ = cache::store(&data);
                Box::new(|_, _| {})
            }),
            Job::Forget(id) => app.job_after(Duration::ZERO, move |_| {
                cache::forget(&id);
                Box::new(|_, _| {})
            }),
        }
    }
}

pub(in super::super) fn view(app: &App, p: &Pal, id: &str, width: f32) -> Option<El> {
    if !local(app) {
        return None;
    }
    let batch = app.kernel.slots.get(&LIMITS);
    let card = batch.accounts.get(id);
    let failed = failed(app, id);
    let loading = card.is_some_and(|card| matches!(card.state, State::Reading(_)));
    let limits = card.and_then(|card| card.last.as_ref());
    let signed_out = card.is_some_and(|card| matches!(card.state, State::SignedOut));
    if signed_out && limits.is_none() {
        return None;
    }
    let stale = card.is_some_and(|item| item.stale(active(app, id), crate::wall_ms()));
    let exhausted =
        !stale && limits.is_some_and(|data| data.windows.iter().any(|w| w.used_percent >= 100.0));
    let label = match (limits, card) {
        (Some(_), _) if stale => copy("Last known", "Последние данные"),
        (Some(_), _) => copy("Updated", "Обновлено"),
        (_, Some(card)) if matches!(card.state, State::Failed(_) | State::SignedOut) => {
            copy("Limits unavailable", "Лимиты недоступны")
        }
        (None, None) if batch.unavailable() => copy("Limits unavailable", "Лимиты недоступны"),
        _ => copy("Checking limits…", "Проверка лимитов…"),
    };
    let note = limits.map_or_else(
        || label.to_owned(),
        |data| {
            let style = if stale {
                opencode_i18n::date::Style::DateTime
            } else {
                opencode_i18n::date::Style::Time
            };
            let time = opencode_i18n::date::format(
                style,
                opencode_ui::style::moment(rune::LocalTime::at(data.observed_at)),
            );
            let plan = plan_name(data.plan.as_deref());
            let status = if failed {
                copy("Refresh failed", "Ошибка обновления")
            } else if exhausted {
                copy("Limit reached", "Лимит исчерпан")
            } else {
                copy("Remaining", "Остаток")
            };
            format!("{plan} · {status} · {label} {time}")
        },
    );
    let button = action(p, "arc-chat-update", copy("Refresh", "Обновить"))
        .key(format!("arc-chat-update-{id}"));
    let button = if loading {
        button.disabled(true).opacity(0.55)
    } else {
        let id = id.to_owned();
        button.on_press(move |app: &mut App| dispatch(app, Event::Priority(id.clone())))
    };
    let header = row()
        .w_full()
        .center_y()
        .gap(6.0)
        .child(
            text(note)
                .font(UI_SMALL)
                .color(if exhausted || failed {
                    p.warning
                } else {
                    p.muted
                })
                .shrink()
                .min_w(0.0)
                .wrap(),
        )
        .child(spacer())
        .children((!signed_out).then_some(button));
    Some(col().w_full().gap(5.0).child(header).children(
        limits.into_iter().flat_map(|data| &data.windows).map(|w| {
            super::window_view(
                p,
                &Window {
                    minutes: w.minutes,
                    remaining: (100.0 - w.used_percent).clamp(0.0, 100.0).round() as u8,
                    reset: w.resets_at,
                },
                width,
            )
        }),
    ))
}

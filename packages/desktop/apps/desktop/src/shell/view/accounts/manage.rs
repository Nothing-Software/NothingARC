//! Explicit account changes for the current local server. A preview never changes a binding.
use std::sync::atomic::{AtomicU64, Ordering};

use opencode_kernel::Slot;
use opencode_kit::client::{ArcAccount, ArcAccountMigration, Server};
use opencode_kit::integration::Connection;
use opencode_kit::servers::ServerKey;
use rune::{El, Tx, col, row, text};

use super::{action, copy, live, quota, session};
use crate::App;
use crate::palette::Pal;
use crate::servers::runtime;
use crate::view::{UI_MED, UI_SMALL};

pub(super) static MANAGE: Slot<State> = Slot::new();
static NEXT: AtomicU64 = AtomicU64::new(1);

#[derive(Default)]
pub(super) enum State {
    #[default]
    Idle,
    Choose(ServerKey, String),
    Pending(u64),
    Review(ServerKey, Pair, ArcAccountMigration),
    Done(String),
    Failed(&'static str),
}

#[derive(Clone)]
pub(super) struct Pair {
    source: String,
    target: String,
}

enum Event {
    Choose(ServerKey, String),
    Preview(ServerKey, String),
    Confirm(ServerKey),
    Activate(String),
    Pin(String, Option<String>),
    Finished(u64, State),
    Back,
}

enum Job {
    Activate(String),
    Pin(String, Option<String>),
    Preview(ServerKey, Pair),
    Commit(Pair, String),
    Refresh,
}

fn step(state: &mut State, event: Event) -> Option<Job> {
    let job = match (&*state, event) {
        (State::Idle, Event::Choose(server, source)) => {
            *state = State::Choose(server, source);
            return None;
        }
        (State::Idle, Event::Activate(id)) => Job::Activate(id),
        (State::Idle, Event::Pin(session, id)) => Job::Pin(session, id),
        (State::Choose(server, source), Event::Preview(current, target)) if *server == current => {
            Job::Preview(
                current,
                Pair {
                    source: source.clone(),
                    target,
                },
            )
        }
        (State::Review(server, pair, preview), Event::Confirm(current))
            if *server == current && preview.count > 0 =>
        {
            Job::Commit(pair.clone(), preview.revision.clone())
        }
        (State::Pending(request), Event::Finished(id, result)) if *request == id => {
            *state = result;
            return matches!(state, State::Done(_)).then_some(Job::Refresh);
        }
        (State::Pending(_), _) => return None,
        (_, Event::Back) => {
            let refresh = matches!(state, State::Failed(_));
            *state = State::Idle;
            return refresh.then_some(Job::Refresh);
        }
        _ => return None,
    };
    *state = State::Pending(NEXT.fetch_add(1, Ordering::Relaxed));
    Some(job)
}

pub(super) fn saving(app: &App) -> bool {
    matches!(app.kernel.slots.get(&MANAGE), State::Pending(_))
}

pub(super) fn reset(app: &mut App) {
    step(app.kernel.slots.get_mut(&MANAGE), Event::Back);
}

fn dispatch(app: &mut App, event: Event) {
    let Some(job) = step(app.kernel.slots.get_mut(&MANAGE), event) else {
        return;
    };
    if matches!(job, Job::Refresh) {
        app.sync_catalogs(None);
        quota::chat::refresh(app);
        return;
    }
    let State::Pending(request) = *app.kernel.slots.get(&MANAGE) else {
        return;
    };
    app.job_async(move |client| async move {
        let result = run(client, job).await;
        Box::new(move |app: &mut App, _: &mut Tx| {
            dispatch(app, Event::Finished(request, result));
        }) as crate::jobs::Apply
    });
}

async fn run(client: Server, job: Job) -> State {
    if !client.is_local() {
        return State::Failed(copy(
            "Choose the local ARC server.",
            "Выберите локальный сервер ARC.",
        ));
    }
    match job {
        Job::Activate(id) => {
            if client.credential_activate(&id).await.is_ok()
                && client
                    .integration(live::OPENAI, None)
                    .await
                    .is_ok_and(|entry| entry.connections.first().is_some_and(|item| item.id == id))
            {
                return State::Done(
                    copy(
                        "Primary account changed. Fixed chats keep their accounts.",
                        "Основной аккаунт изменён. Привязки чатов сохранены.",
                    )
                    .to_owned(),
                );
            }
        }
        Job::Pin(session, id) => {
            let account = id.map_or(ArcAccount::Primary, ArcAccount::Fixed);
            if client.set_arc_account(&session, &account).await.is_ok() {
                let message = if matches!(account, ArcAccount::Fixed(_)) {
                    copy(
                        "This chat will use the selected account for the next message.",
                        "Следующее сообщение в этом чате отправится с выбранного аккаунта.",
                    )
                } else {
                    copy(
                        "This chat will follow the primary account from the next message.",
                        "Со следующего сообщения этот чат будет использовать основной аккаунт.",
                    )
                };
                return State::Done(message.to_owned());
            }
        }
        Job::Preview(server, pair) => {
            return match client
                .migrate_arc_account(&pair.source, &pair.target, None)
                .await
            {
                Ok(preview) => State::Review(server, pair, preview),
                Err(_) => State::Failed(copy(
                    "Check both connections and the ARC server version.",
                    "Проверьте оба подключения и версию сервера ARC.",
                )),
            };
        }
        Job::Commit(pair, revision) => {
            return match client
                .migrate_arc_account(&pair.source, &pair.target, Some(&revision))
                .await
            {
                Ok(result) if result.revision == revision => State::Done(format!(
                    "{} {} · Codex · {}",
                    copy("Chats moved", "Перенесено чатов"),
                    result.count,
                    result.target_label
                )),
                Err(error) if error.status() == Some(409) => State::Failed(copy(
                    "Accounts or chats changed. Nothing moved. Review the list again.",
                    "Список изменился. Чаты не перенесены. Проверьте выбор заново.",
                )),
                _ => State::Failed(copy(
                    "Could not verify the transfer. Reopen the preview to check the remaining chats.",
                    "Результат не подтверждён. Откройте перенос снова, чтобы проверить оставшиеся чаты.",
                )),
            };
        }
        Job::Refresh => unreachable!(),
    }
    State::Failed(copy(
        "Could not verify the selection. Refresh the accounts.",
        "Не удалось подтвердить выбор. Обновите список аккаунтов.",
    ))
}

pub(super) fn actions(
    app: &App,
    p: &Pal,
    account: &Connection,
    primary: bool,
    width: f32,
) -> Option<El> {
    if !app.live_server_ref().is_some_and(Server::is_local) {
        return None;
    }
    let mut buttons = Vec::new();
    if account.status.is_some()
        && let Some(method) = account.method_id.clone()
    {
        let id = account.id.clone();
        buttons.push(
            action(p, "arc-reconnect", copy("Sign in again", "Войти снова"))
                .key(format!("arc-reconnect-{id}"))
                .on_press(move |app: &mut App, tx: &mut Tx| {
                    super::close(app, tx);
                    app.open_connect_accounts(live::OPENAI, true, tx);
                    crate::connect::connect_event(
                        app,
                        crate::connect::dialog::Event::AccountReconnect {
                            id: id.clone(),
                            method: method.clone(),
                        },
                        tx,
                    );
                }),
        );
    }
    if let Some(session) = app.active_session_id()
        && session::local_server(app, session).as_ref() == Some(runtime::active(app))
        && let Some(pinned) = quota::chat::pinned(app, session, &account.id)
        && (pinned || account.status.is_none())
    {
        let session = session.to_owned();
        let id = account.id.clone();
        let label = if pinned {
            copy("Unpin from chat", "Открепить от чата")
        } else {
            copy("Use for this chat", "Для этого чата")
        };
        buttons.push(
            action(p, "arc-pin", label)
                .key(format!("arc-pin-{id}"))
                .on_press(move |app: &mut App| {
                    if app.active_session_id() == Some(session.as_str())
                        && session::local_server(app, &session).as_ref()
                            == Some(runtime::active(app))
                    {
                        dispatch(
                            app,
                            Event::Pin(session.clone(), (!pinned).then(|| id.clone())),
                        );
                    }
                }),
        );
    }
    if account.status.is_none() && !primary {
        let id = account.id.clone();
        buttons.push(
            action(p, "arc-primary", copy("Make primary", "Сделать основным"))
                .key(format!("arc-primary-{id}"))
                .on_press(move |app: &mut App| dispatch(app, Event::Activate(id.clone()))),
        );
    }
    if live::is_sharing(account) {
        let id = account.id.clone();
        buttons.push(
            action(
                p,
                "arc-move",
                copy("Move chats to Codex", "Перенести в Codex"),
            )
            .key(format!("arc-move-{id}"))
            .on_press(move |app: &mut App| {
                dispatch(app, Event::Choose(runtime::active(app).clone(), id.clone()));
            }),
        );
    }
    if buttons.is_empty() {
        return None;
    }
    let layout = if width >= 480.0 { row() } else { col() };
    Some(layout.w_full().gap(5.0).children(buttons))
}

pub(super) fn view(app: &App, p: &Pal) -> Option<El> {
    let state = app.kernel.slots.get(&MANAGE);
    let note = |label: &'static str| text(label).font(UI_SMALL).color(p.muted).wrap().w_full();
    let mut body = col().key("arc-manage-body").w_full().gap(8.0);
    let mut controls = row().key("arc-manage-actions").w_full().gap(6.0);
    match state {
        State::Idle => return None,
        State::Pending(_) => return Some(note(copy("Updating…", "Обновление…"))),
        State::Done(message) => {
            body = body.child(
                text(message.clone())
                    .font(UI_MED)
                    .color(p.text)
                    .wrap()
                    .w_full(),
            )
        }
        State::Failed(message) => {
            body = body.child(
                text(*message)
                    .font(UI_SMALL)
                    .color(p.warning)
                    .wrap()
                    .w_full(),
            )
        }
        State::Choose(server, source) if server == runtime::active(app) => {
            let targets = live::integration(app)
                .into_iter()
                .flat_map(|entry| &entry.connections)
                .filter(|item| {
                    live::is_account(item) && live::is_codex(item) && item.status.is_none()
                })
                .map(|item| {
                    let id = item.id.clone();
                    let label = format!("Codex · {}", item.label);
                    super::action_frame(p, "arc-target")
                        .key(format!("arc-target-{id}"))
                        .label(label.clone())
                        .child(text(label).font(UI_MED).color(p.text).shrink().min_w(0.0))
                        .on_press(move |app: &mut App| {
                            dispatch(
                                app,
                                Event::Preview(runtime::active(app).clone(), id.clone()),
                            );
                        })
                })
                .collect::<Vec<_>>();
            if targets.is_empty() {
                body = body.child(note(copy(
                    "Add a Codex browser or device code connection first.",
                    "Сначала добавьте аккаунт через Codex browser или Codex device code.",
                )));
            } else {
                let name = live::integration(app)
                    .and_then(|entry| entry.connections.iter().find(|item| item.id == *source))
                    .map(|item| item.label.as_str())
                    .unwrap_or_default();
                body = body
                    .child(
                        text(format!("ChatGPT · {name}"))
                            .font(UI_MED)
                            .color(p.text)
                            .wrap()
                            .w_full(),
                    )
                    .child(note(copy(
                        "Choose the destination account",
                        "Выберите аккаунт для переноса",
                    )))
                    .child(
                        session_view::scroller::scroller("arc-migration-targets").build::<App>(
                            p,
                            col().w_full().max_h(240.0).min_h(0.0),
                            col().w_full().gap(5.0).children(targets),
                        ),
                    );
            }
        }
        State::Review(server, _, preview) if server == runtime::active(app) => {
            body = body
                .child(
                    text(format!(
                        "ChatGPT · {} → Codex · {}",
                        preview.source_label, preview.target_label
                    ))
                    .font(UI_MED)
                    .color(p.text)
                    .wrap()
                    .w_full(),
                )
                .child(
                    text(format!(
                        "{} · {}",
                        copy("Chats including archived", "Чаты с учётом архива"),
                        preview.count
                    ))
                    .font(UI_MED)
                    .color(p.text),
                );
            if preview.count > 0 {
                body = body.child(note(copy(
                    "Future messages in these chats will use Codex. Both logins and the primary account stay unchanged.",
                    "Новые сообщения пойдут через Codex. Оба входа и выбор основного аккаунта сохранятся.",
                )));
                controls = controls.child(
                    action(p, "arc-confirm", copy("Move chats", "Перенести чаты")).on_press(
                        |app: &mut App| dispatch(app, Event::Confirm(runtime::active(app).clone())),
                    ),
                );
            }
        }
        _ => body = body.child(note(copy("Server changed.", "Сервер изменился."))),
    }
    Some(
        body.child(
            controls.child(
                action(p, "arc-back", copy("Back", "Назад"))
                    .on_press(|app: &mut App| dispatch(app, Event::Back)),
            ),
        ),
    )
}

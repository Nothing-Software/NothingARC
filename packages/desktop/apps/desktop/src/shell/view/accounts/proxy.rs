use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use opencode_kernel::{EscapeLayer, KernelBuilder, OverlayRegistration, Slot};
use opencode_kit::client::{
    ArcProxyInventory, ArcProxyLogin, ArcProxyProfile, ArcProxyTraffic, Server,
};
use opencode_kit::integration::AttemptStatus;
use rune::{Cx, El, SecretInput, TextEdit, Tx, col, row, spacer, text};
use rune_kit::TextInput;
use serde_json::{Value, json};

use super::{action, copy, live};
use crate::App;
use crate::palette::Pal;
use crate::view::{UI_MED, UI_SMALL};

mod traffic;

static PROXY: Slot<State> = Slot::new();
static NEXT: AtomicU64 = AtomicU64::new(1);
const OVERLAY: &str = "arc.proxy";
const LOGIN_PARTITION: &str = browser_pane::ARC_LOGIN_PARTITION;

#[derive(Default)]
enum State {
    #[default]
    Closed,
    Loading(u64),
    Ready(ArcProxyInventory, Page, Option<&'static str>),
    Login(ArcProxyLogin),
    Waiting {
        attempt: String,
        tab: u64,
    },
    Failed(&'static str),
}

enum Page {
    Profiles,
    Edit(Draft),
    Assign { id: String, name: String },
    Traffic(Period, Vec<ArcProxyTraffic>),
}

struct Draft {
    id: Option<String>,
    name: TextEdit,
    address: TextEdit,
    username: TextEdit,
    password: SecretInput,
    authentication: Authentication,
}

enum Authentication {
    Keep,
    Remove,
}

impl Draft {
    fn new(profile: Option<&ArcProxyProfile>) -> Self {
        Self {
            id: profile.map(|item| item.id.clone()),
            name: TextEdit::new(profile.map_or("", |item| &item.name)),
            address: TextEdit::new(profile.map_or("", |item| &item.address)),
            username: TextEdit::new(""),
            password: SecretInput::default(),
            authentication: Authentication::Keep,
        }
    }

    fn data(&self) -> Value {
        let mut data = json!({ "name": self.name.text, "address": self.address.text });
        if let Some(id) = &self.id {
            data["id"] = json!(id);
        }
        if !self.username.text.is_empty() {
            data["auth"] = self.password.expose_secret(
                |secret| json!({ "username": self.username.text, "password": secret }),
            );
        } else if matches!(self.authentication, Authentication::Remove) {
            data["auth"] = Value::Null;
        }
        data
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Period {
    Day,
    Week,
    Month,
}

impl Period {
    fn key(self) -> &'static str {
        match self {
            Self::Day => "day",
            Self::Week => "week",
            Self::Month => "month",
        }
    }
}

enum Job {
    List,
    Assign(String, String),
    Save(Value),
    Remove(String),
    Check(String),
    Bind(String, Option<String>),
    Traffic(Period),
    Login(String, Option<String>),
}

pub(super) fn register(builder: &mut KernelBuilder<App>) {
    builder.register_slot(&PROXY);
    builder.register_overlay(
        OverlayRegistration::new(OVERLAY)
            .with_is_open(shown)
            .with_render(crate::overlays::layer::DIALOG, view)
            .with_dismiss(close),
    );
    builder.register_escape_layer(EscapeLayer::new(
        "escape.arc-proxy",
        crate::overlays::escape_band::PAGE_POPOVER,
        shown,
        |app, _, tx| close(app, tx),
    ));
    builder.schedule(crate::tick::stage::INGEST_STREAM, "arc.proxy.sign-in", |app, _, tx| {
        if matches!(app.kernel.slots.get(&PROXY), State::Waiting { tab, .. } if app.workspace_panes.browser.host.tab(*tab).is_none()) {
            close(app, tx);
            return true;
        }
        false
    });
}

fn shown(app: &App) -> bool {
    !matches!(
        app.kernel.slots.get(&PROXY),
        State::Closed | State::Waiting { .. }
    )
}

pub(super) fn supported(app: &App) -> bool {
    app.live_server_ref().is_some_and(Server::is_local)
}

pub(super) fn open(app: &mut App, tx: &mut Tx) {
    super::close(app, tx);
    close(app, tx);
    dispatch(app, Job::List);
}

pub(super) fn assign(app: &mut App, tx: &mut Tx, id: &str, name: &str) {
    super::close(app, tx);
    close(app, tx);
    dispatch(app, Job::Assign(id.to_owned(), name.to_owned()));
}

fn close(app: &mut App, _: &mut Tx) {
    match std::mem::take(app.kernel.slots.get_mut(&PROXY)) {
        State::Login(login) => cancel(app, login.attempt_id),
        State::Waiting { attempt, tab } => {
            close_browser(app, &attempt, tab);
            cancel(app, attempt);
        }
        _ => {}
    }
}

fn close_browser(app: &mut App, attempt: &str, tab: u64) {
    let host = &mut app.workspace_panes.browser.host;
    host.set_partition_proxy(&format!("{LOGIN_PARTITION}{attempt}"), None);
    host.close_tab(tab);
}

fn cancel(app: &mut App, attempt: String) {
    app.job_async(move |client| async move {
        let _ = client.oauth_cancel(live::OPENAI, &attempt, None).await;
        Box::new(|_: &mut App, _: &mut Tx| {}) as crate::jobs::Apply
    });
}

fn dispatch(app: &mut App, job: Job) {
    if !supported(app) {
        return;
    }
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    *app.kernel.slots.get_mut(&PROXY) = State::Loading(id);
    app.job_async(move |client| async move {
        let result = run(&client, job).await.unwrap_or_else(State::Failed);
        Box::new(move |app: &mut App, _: &mut Tx| {
            let state = app.kernel.slots.get_mut(&PROXY);
            if matches!(state, State::Loading(current) if *current == id) {
                *state = result;
            } else if let State::Login(login) = result {
                cancel(app, login.attempt_id);
            }
        }) as crate::jobs::Apply
    });
}

async fn run(client: &Server, job: Job) -> Result<State, &'static str> {
    if !client.is_local() {
        return Err(copy(
            "Choose the local ARC server.",
            "Выберите локальный сервер ARC.",
        ));
    }
    let mut notice = None;
    let page = match job {
        Job::List => Page::Profiles,
        Job::Assign(id, name) => Page::Assign { id, name },
        Job::Save(form) => {
            client.arc_proxy_save(form).await.map_err(|_| {
                copy(
                    "Could not save proxy. Check the address and credentials.",
                    "Не удалось сохранить прокси. Проверьте адрес и учётные данные.",
                )
            })?;
            Page::Profiles
        }
        Job::Remove(id) => {
            client.arc_proxy_remove(&id).await.map_err(|_| {
                copy(
                    "Could not delete proxy. Reassign accounts first.",
                    "Не удалось удалить прокси. Сначала переназначьте аккаунты.",
                )
            })?;
            Page::Profiles
        }
        Job::Check(id) => {
            notice = Some(if client.arc_proxy_check(&id).await.is_ok() {
                copy(
                    "Codex is reachable through this proxy.",
                    "Codex доступен через этот прокси.",
                )
            } else {
                copy(
                    "Codex is unreachable through this proxy.",
                    "Codex недоступен через этот прокси.",
                )
            });
            Page::Profiles
        }
        Job::Bind(account, proxy) => {
            client
                .arc_proxy_bind(&account, proxy.as_deref())
                .await
                .map_err(|_| {
                    copy(
                        "Could not change the account proxy.",
                        "Не удалось изменить прокси аккаунта.",
                    )
                })?;
            notice = Some(copy("Account proxy saved.", "Прокси аккаунта сохранён."));
            Page::Profiles
        }
        Job::Traffic(period) => {
            client.invalidate_inflight_gets();
            let rows = client.arc_proxy_traffic(period.key()).await.map_err(|_| {
                copy(
                    "Could not load proxy traffic.",
                    "Не удалось загрузить статистику прокси.",
                )
            })?;
            Page::Traffic(period, rows)
        }
        Job::Login(proxy, account) => {
            return client
                .arc_proxy_login(&proxy, account.as_deref())
                .await
                .map(State::Login)
                .map_err(|_| {
                    copy(
                        "Could not start Codex sign-in through this proxy.",
                        "Не удалось начать вход в Codex через этот прокси.",
                    )
                });
        }
    };
    client.invalidate_inflight_gets();
    let inventory = client.arc_proxy_inventory().await.map_err(|_| {
        copy(
            "Could not load the saved proxies.",
            "Не удалось загрузить сохранённые прокси.",
        )
    })?;
    Ok(State::Ready(inventory, page, notice))
}

fn begin_browser(app: &mut App, _: &mut Tx) {
    let State::Login(login) = std::mem::take(app.kernel.slots.get_mut(&PROXY)) else {
        return;
    };
    let local = login.experimental.browser_proxy;
    if login.url != "https://auth.openai.com/codex/device"
        || local.host != "127.0.0.1"
        || local.port == 0
    {
        cancel(app, login.attempt_id);
        *app.kernel.slots.get_mut(&PROXY) = State::Failed(copy(
            "Invalid sign-in route.",
            "Недействительный маршрут входа.",
        ));
        return;
    }
    let attempt = login.attempt_id;
    let context = browser_pane::ContextKind::RemoteServer {
        server_id: format!("{LOGIN_PARTITION}{attempt}"),
        proxy: Some(browser_pane::RemoteProxyConfig {
            host: local.host,
            port: local.port,
            username: Some(local.username),
            password: Some(local.password),
            realm: Some(local.realm),
        }),
    };
    let tab =
        app.open_new_browser_tab_with_context(None, &login.url, None, true, false, context, None);
    if tab == 0 {
        cancel(app, attempt);
        *app.kernel.slots.get_mut(&PROXY) = State::Failed(copy(
            "The embedded browser did not open.",
            "Встроенный браузер не открылся.",
        ));
        return;
    }
    *app.kernel.slots.get_mut(&PROXY) = State::Waiting {
        attempt: attempt.clone(),
        tab,
    };
    app.job_async(move |client| async move {
        let success = loop {
            match client.oauth_status(live::OPENAI, &attempt, None).await {
                Ok(AttemptStatus::Complete) => break true,
                Ok(AttemptStatus::Pending(_)) => opencode_kit::async_task::sleep_async(Duration::from_secs(2)).await,
                _ => break false,
            }
        };
        Box::new(move |app: &mut App, _: &mut Tx| {
            if matches!(app.kernel.slots.get(&PROXY), State::Waiting { attempt: current, .. } if current == &attempt) {
                close_browser(app, &attempt, tab);
                if success {
                    app.sync_catalogs(None);
                    dispatch(app, Job::List);
                } else {
                    *app.kernel.slots.get_mut(&PROXY) = State::Failed(copy("Codex sign-in did not complete.", "Вход в Codex не завершён."));
                }
            }
        }) as crate::jobs::Apply
    });
}

fn editor(app: &mut App) -> &mut Draft {
    let State::Ready(_, Page::Edit(draft), _) = app.kernel.slots.get_mut(&PROXY) else {
        unreachable!("proxy editor is only active on its form")
    };
    draft
}

fn edit(app: &mut App, profile: Option<&ArcProxyProfile>) {
    if let State::Ready(_, page, notice) = app.kernel.slots.get_mut(&PROXY) {
        *page = Page::Edit(Draft::new(profile));
        *notice = None;
    }
}

fn submit(app: &mut App, _: &mut Tx) {
    let draft = editor(app);
    if !draft.name.text.trim().is_empty() && !draft.address.text.trim().is_empty() {
        let data = draft.data();
        dispatch(app, Job::Save(data));
    }
}

fn view(app: &App, cx: &mut Cx<App>) -> Vec<El> {
    let p = &crate::palette::pal(app.dark(cx));
    let title = copy("Proxies", "Прокси");
    let show = |words: &'static str| text(words).font(UI_SMALL).color(p.muted).wrap();
    let body = match app.kernel.slots.get(&PROXY) {
        State::Closed | State::Waiting { .. } => return Vec::new(),
        State::Loading(_) => show(copy("Loading…", "Загрузка…")),
        State::Failed(message) => col().gap(8.0).child(show(message)).child(
            action(p, "arc-proxy-retry", copy("Reload", "Обновить"))
                .on_press(|app: &mut App| dispatch(app, Job::List)),
        ),
        State::Login(login) => col()
            .gap(8.0)
            .child(show(copy(
                "Enter this code in the embedded browser. The browser uses the selected proxy.",
                "Введите этот код во встроенном браузере. Браузер использует выбранный прокси.",
            )))
            .child(
                text(login.instructions.clone())
                    .font(UI_MED)
                    .color(p.text)
                    .wrap(),
            )
            .children(login.instructions.strip_prefix("Enter code: ").map(|code| {
                let code = code.to_owned();
                action(
                    p,
                    "arc-proxy-copy-code",
                    copy("Copy code", "Скопировать код"),
                )
                .on_press(move |_: &mut App, tx: &mut Tx| tx.copy(code.clone()))
            }))
            .child(
                action(
                    p,
                    "arc-proxy-open-login",
                    copy("Open sign-in", "Открыть вход"),
                )
                .on_press(begin_browser),
            ),
        State::Ready(inventory, page, notice) => {
            let body = match page {
                Page::Profiles => profiles(p, inventory),
                Page::Edit(draft) => form(p, draft),
                Page::Assign { id, name } => assignment(p, inventory, id, name),
                Page::Traffic(period, stats) => traffic::view(app, p, inventory, *period, stats),
            };
            col()
                .w_full()
                .gap(8.0)
                .children(notice.map(show))
                .child(body)
        }
    };
    let card = col()
        .w_full()
        .padding(16.0)
        .gap(12.0)
        .child(
            row()
                .w_full()
                .center_y()
                .child(text(title).font(UI_MED).color(p.text).role("heading"))
                .child(spacer())
                .child(action(p, "arc-proxy-close", copy("Close", "Закрыть")).on_press(close)),
        )
        .child(
            session_view::scroller::scroller("arc-proxy-scroll").build::<App>(
                p,
                col().w_full().shrink().min_h(0.0),
                body,
            ),
        );
    let card = crate::widgets::sized(
        card,
        crate::widgets::DialogSize::Large,
        crate::widgets::Fit::Content,
        crate::widgets::dialog_window(cx, app.effective_zoom()),
    );
    crate::widgets::modal(
        "arc-proxy-modal",
        p,
        col()
            .key(OVERLAY)
            .role("dialog")
            .label(title)
            .modal_tx(true, close)
            .child(card),
        None,
    )
}

fn profiles(p: &Pal, inventory: &ArcProxyInventory) -> El {
    col()
        .w_full()
        .gap(8.0)
        .child(
            row()
                .w_full()
                .gap(8.0)
                .flex_wrap()
                .child(
                    action(p, "arc-proxy-add", copy("Add proxy", "Добавить прокси"))
                        .on_press(|app: &mut App| edit(app, None)),
                )
                .child(
                    action(p, "arc-proxy-traffic", copy("Traffic", "Трафик"))
                        .on_press(|app: &mut App| dispatch(app, Job::Traffic(Period::Day))),
                ),
        )
        .children(inventory.profiles.iter().map(|profile| {
            let edit_profile = profile.clone();
            let check = profile.id.clone();
            let remove = profile.id.clone();
            let login = profile.id.clone();
            let assigned = inventory
                .bindings
                .iter()
                .filter(|binding| binding.proxy_id == profile.id)
                .count();
            col()
                .gap(4.0)
                .w_full()
                .padding(8.0)
                .fill(p.layer2)
                .child(text(profile.name.clone()).font(UI_MED).color(p.text))
                .child(
                    text(format!(
                        "{} · {}: {}{}",
                        profile.address,
                        copy("Accounts", "Аккаунты"),
                        assigned,
                        if profile.authenticated {
                            " · Basic"
                        } else {
                            ""
                        }
                    ))
                    .font(UI_SMALL)
                    .color(p.muted)
                    .wrap(),
                )
                .child(
                    row()
                        .w_full()
                        .gap(6.0)
                        .flex_wrap()
                        .child(
                            action(p, "arc-proxy-edit", copy("Edit", "Изменить"))
                                .key(format!("arc-proxy-edit-{}", profile.id))
                                .on_press(move |app: &mut App| edit(app, Some(&edit_profile))),
                        )
                        .child(
                            action(p, "arc-proxy-check", copy("Check", "Проверить"))
                                .key(format!("arc-proxy-check-{}", profile.id))
                                .on_press(move |app: &mut App| {
                                    dispatch(app, Job::Check(check.clone()))
                                }),
                        )
                        .child(
                            action(
                                p,
                                "arc-proxy-login",
                                copy("Connect Codex", "Подключить Codex"),
                            )
                            .key(format!("arc-proxy-login-{}", profile.id))
                            .on_press(move |app: &mut App| {
                                dispatch(app, Job::Login(login.clone(), None))
                            }),
                        )
                        .child(
                            action(p, "arc-proxy-delete", copy("Delete", "Удалить"))
                                .key(format!("arc-proxy-delete-{}", profile.id))
                                .disabled(assigned != 0)
                                .on_press(move |app: &mut App| {
                                    dispatch(app, Job::Remove(remove.clone()))
                                }),
                        ),
                )
        }))
}

fn form(p: &Pal, draft: &Draft) -> El {
    let k = &crate::palette::kit(p);
    let field = |key: &'static str,
                 name: &'static str,
                 edit: &TextEdit,
                 pick: fn(&mut App) -> &mut TextEdit| {
        TextInput::new(edit)
            .large()
            .width(None)
            .label(name)
            .placeholder(name.to_owned())
            .selection_style(p.field_selection)
            .on_edit(pick)
            .build(k)
            .key(key)
    };
    col()
        .w_full()
        .gap(8.0)
        .child(field(
            "arc-proxy-name",
            copy("Name", "Название"),
            &draft.name,
            |app| &mut editor(app).name,
        ))
        .child(field(
            "arc-proxy-address",
            "http://proxy.example.com:8080",
            &draft.address,
            |app| &mut editor(app).address,
        ))
        .child(field(
            "arc-proxy-user",
            copy("Username (optional)", "Имя пользователя (необязательно)"),
            &draft.username,
            |app| &mut editor(app).username,
        ))
        .child(crate::servers::dialog::secret_field(
            k,
            p.field_selection,
            &draft.password,
            copy("Proxy password", "Пароль прокси"),
            copy("Proxy password", "Пароль прокси"),
            false,
            "arc-proxy-password",
            |app| &mut editor(app).password,
            |_, _| {},
            submit,
        ))
        .child(
            row()
                .gap(8.0)
                .child(
                    action(p, "arc-proxy-back", copy("Back", "Назад"))
                        .on_press(|app: &mut App| dispatch(app, Job::List)),
                )
                .children(draft.id.as_ref().map(|_| {
                    action(
                        p,
                        "arc-proxy-clear-auth",
                        if matches!(draft.authentication, Authentication::Remove) {
                            copy(
                                "Authentication will be removed",
                                "Авторизация будет удалена",
                            )
                        } else {
                            copy(
                                "Remove saved authentication",
                                "Удалить сохранённую авторизацию",
                            )
                        },
                    )
                    .on_press(|app: &mut App| {
                        let draft = editor(app);
                        draft.authentication = Authentication::Remove;
                        draft.username = TextEdit::new("");
                        draft.password.clear_and_hide();
                    })
                }))
                .child(action(p, "arc-proxy-save", copy("Save", "Сохранить")).on_press(submit)),
        )
}

fn assignment(p: &Pal, inventory: &ArcProxyInventory, id: &str, name: &str) -> El {
    let current = inventory
        .bindings
        .iter()
        .find(|binding| binding.credential_id == id);
    let direct = id.to_owned();
    let reconnect = current.map(|binding| {
        let proxy = binding.proxy_id.clone();
        let account = id.to_owned();
        action(
            p,
            "arc-proxy-reconnect",
            copy(
                "Sign in through assigned proxy",
                "Войти через назначенный прокси",
            ),
        )
        .on_press(move |app: &mut App| {
            dispatch(app, Job::Login(proxy.clone(), Some(account.clone())))
        })
    });
    col()
        .w_full()
        .gap(8.0)
        .child(
            text(format!(
                "{} · {}",
                copy("Assign proxy", "Назначить прокси"),
                name
            ))
            .font(UI_MED)
            .color(p.text),
        )
        .child(
            action(p, "arc-proxy-direct", copy("No proxy", "Без прокси"))
                .disabled(current.is_none())
                .on_press(move |app: &mut App| dispatch(app, Job::Bind(direct.clone(), None))),
        )
        .children(inventory.profiles.iter().map(|profile| {
            let proxy = profile.id.clone();
            let account = id.to_owned();
            let selected = current.is_some_and(|binding| binding.proxy_id == profile.id);
            row()
                .w_full()
                .gap(6.0)
                .center_y()
                .child(text(profile.name.clone()).font(UI_SMALL).color(p.text))
                .child(spacer())
                .child(
                    action(
                        p,
                        "arc-proxy-assign",
                        if selected {
                            copy("Assigned", "Назначен")
                        } else {
                            copy("Assign", "Назначить")
                        },
                    )
                    .key(format!("arc-proxy-assign-{}", profile.id))
                    .disabled(selected)
                    .on_press(move |app: &mut App| {
                        dispatch(app, Job::Bind(account.clone(), Some(proxy.clone())))
                    }),
                )
        }))
        .children(reconnect)
        .child(
            action(
                p,
                "arc-proxy-profiles",
                copy("Manage proxies", "Управление прокси"),
            )
            .on_press(|app: &mut App| dispatch(app, Job::List)),
        )
}

use std::sync::atomic::{AtomicU64, Ordering};

use opencode_kernel::AppOverlays;
use opencode_kit::client::ArcAccount;
use opencode_kit::servers::ServerKey;
use opencode_pickers::presets::{BOLT, STAR};
use opencode_ui::{focus::FocusExt, style::CONTROL_RADIUS};
use rune::{El, Icon, Tx, col, el, icon, row, spacer, text};
use rune_theme_opencode::icons as ic;

use super::{
    CLOSE, Content, Event, GLYPH, OVERLAY, PANEL, Panel, close, copy, is_open, live, quota, step,
};
use crate::App;
use crate::palette::Pal;
use crate::servers::runtime;
use crate::view::UI_SMALL;

const TRIGGER: &str = "arc-session-account-trigger";
pub(in crate::shell::view) const WIDTH: f32 = 28.0;
static NEXT_REQUEST: AtomicU64 = AtomicU64::new(1);

pub(super) struct Picker {
    server: ServerKey,
    session: String,
    request: u64,
    state: State,
}

enum State {
    Loading,
    Ready(ArcAccount),
    Saving,
    Failed(String),
}

impl Picker {
    pub(super) fn saving(&self) -> bool {
        matches!(self.state, State::Saving)
    }
}

pub(in crate::shell::view) fn shows_composer_button(s: &App, provider: &str) -> bool {
    provider == live::OPENAI
        && s.active_session_id()
            .and_then(|id| local_server(s, id))
            .is_some()
}

pub(super) fn local_server(s: &App, session: &str) -> Option<ServerKey> {
    let key = runtime::session_server_key(s, session)?;
    runtime::live_server_for_key(s, &key)?
        .is_local()
        .then_some(key)
}

pub(in crate::shell::view) fn composer_button(p: &Pal) -> El {
    let title = copy("Choose account for this chat", "Выбрать аккаунт для чата");
    el().key(TRIGGER)
        .role("button")
        .label_static(title)
        .help(title)
        .size(WIDTH, WIDTH)
        .center()
        .radius(CONTROL_RADIUS)
        .hover(p.hover)
        .focus_inset(p)
        .child(icon(&GLYPH, 16.0).color(p.icon_muted))
        .on_press(open)
}

fn open(s: &mut App, tx: &mut Tx) {
    if is_open(s) {
        close(s, tx);
        return;
    }
    let Some(session) = s.active_session_id().map(str::to_owned) else {
        return;
    };
    let Some(server) = local_server(s, &session) else {
        return;
    };
    let request = NEXT_REQUEST.fetch_add(1, Ordering::Relaxed);
    step(
        s.kernel.slots.get_mut(&PANEL),
        Event::Open {
            anchor: TRIGGER,
            content: Content::Session(Picker {
                server: server.clone(),
                session: session.clone(),
                request,
                state: State::Loading,
            }),
        },
    );
    s.on_overlay_opened(OVERLAY, Some(TRIGGER.to_owned()));
    tx.focus(CLOSE, tx.focus_visible());
    runtime::with_server_no_snap(s, &server, |s| s.sync_catalogs(None));
    fetch(s, server, session, request, None);
}

pub(super) fn reload(s: &mut App) {
    let Panel::Open {
        content: Content::Session(picker),
        ..
    } = s.kernel.slots.get_mut(&PANEL)
    else {
        return;
    };
    if picker.saving() {
        return;
    }
    picker.request = NEXT_REQUEST.fetch_add(1, Ordering::Relaxed);
    let (server, session, request) = (
        picker.server.clone(),
        picker.session.clone(),
        picker.request,
    );
    fetch(s, server, session, request, None);
}

fn select(s: &mut App, value: ArcAccount) {
    let current = s.active_session_id().map(str::to_owned);
    let Panel::Open {
        content: Content::Session(picker),
        ..
    } = s.kernel.slots.get_mut(&PANEL)
    else {
        return;
    };
    if current.as_deref() != Some(picker.session.as_str())
        || !matches!(picker.state, State::Ready(_))
        || matches!(
            (&picker.state, &value),
            (State::Ready(ArcAccount::Auto(_)), ArcAccount::Auto(_))
        )
    {
        return;
    }
    let request = NEXT_REQUEST.fetch_add(1, Ordering::Relaxed);
    picker.request = request;
    picker.state = State::Saving;
    let (server, session) = (picker.server.clone(), picker.session.clone());
    fetch(s, server, session, request, Some(value));
}

fn fetch(
    s: &mut App,
    server: ServerKey,
    session: String,
    request: u64,
    change: Option<ArcAccount>,
) {
    runtime::with_server_no_snap(s, &server, |s| {
        s.job_async(move |client| async move {
            let changed = change.is_some();
            let response = match change {
                Some(account) => client.set_arc_account(&session, &account).await,
                None => client.arc_account(&session).await,
            }
            .map_err(|error| error.to_string());
            Box::new(move |s: &mut App, _: &mut Tx| {
                let Panel::Open {
                    content: Content::Session(picker),
                    ..
                } = s.kernel.slots.get_mut(&PANEL)
                else {
                    return;
                };
                if picker.request == request {
                    picker.state = match response {
                        Ok(value) => State::Ready(value),
                        Err(error) => State::Failed(error),
                    };
                    if changed && matches!(picker.state, State::Ready(_)) {
                        super::quota::chat::refresh(s);
                    }
                }
            }) as crate::jobs::Apply
        })
    });
}

pub(super) fn view(s: &App, p: &Pal, picker: &Picker) -> El {
    if s.active_session_id() != Some(picker.session.as_str()) {
        return text(copy(
            "The active chat changed. Reopen the account picker.",
            "Активный чат изменился. Откройте выбор аккаунта снова.",
        ))
        .font(UI_SMALL)
        .color(p.muted);
    }
    let selected = match &picker.state {
        State::Loading => {
            return text(copy(
                "Loading account selection…",
                "Загрузка выбора аккаунта…",
            ))
            .font(UI_SMALL)
            .color(p.muted);
        }
        State::Saving => {
            return text(copy(
                "Saving account selection…",
                "Сохранение выбора аккаунта…",
            ))
            .font(UI_SMALL)
            .color(p.muted);
        }
        State::Failed(error) => return text(error.clone()).font(UI_SMALL).color(p.warning),
        State::Ready(selected) => selected,
    };
    let integration = live::integration(s);
    let primary = integration.and_then(|entry| entry.connections.first());
    let mut rows = col()
        .key("arc-fixed-accounts")
        .w_full()
        .gap(3.0)
        .child(choice(
            p,
            "arc-fixed-primary".to_owned(),
            &STAR,
            copy("Primary", "Основной"),
            primary.map_or("", |item| item.label.as_str()),
            matches!(selected, ArcAccount::Primary),
            |s| select(s, ArcAccount::Primary),
        ));
    if let Some(integration) = integration {
        if matches!(selected, ArcAccount::Auto(_))
            || integration
                .connections
                .iter()
                .any(|item| live::is_account(item) && live::is_codex(item))
        {
            rows = rows
                .child(choice(
                    p,
                    "arc-account-auto".to_owned(),
                    &BOLT,
                    copy("Auto", "Авто"),
                    copy("Model and quota", "По модели и квоте"),
                    matches!(selected, ArcAccount::Auto(_)),
                    |s| select(s, ArcAccount::Auto(None)),
                ))
                .child(
                    text(copy(
                        "Auto may share this chat with any connected Codex account.",
                        "В режиме «Авто» контекст доступен любому из подключённых аккаунтов Codex.",
                    ))
                    .font(UI_SMALL)
                    .color(p.muted)
                    .wrap()
                    .w_full()
                    .px(8.0)
                    .py(4.0),
                );
        }
        let accounts = integration.connections.iter().filter(|item| {
            live::is_account(item) && (live::is_sharing(item) || live::is_codex(item))
        });
        if accounts.clone().next().is_some() {
            rows = rows.child(
                text(copy("Pin an account", "Закрепить аккаунт"))
                    .font(UI_SMALL)
                    .color(p.muted)
                    .px(8.0)
                    .mt(6.0),
            );
        }
        for account in accounts {
            let id = account.id.clone();
            rows = rows.child(
                choice(
                    p,
                    format!("arc-fixed-{id}"),
                    &GLYPH,
                    &account.label,
                    if live::is_codex(account) {
                        quota::chat::plan(s, &id)
                    } else {
                        "ChatGPT"
                    },
                    matches!(selected, ArcAccount::Fixed(current) if current == &id),
                    move |s| select(s, ArcAccount::Fixed(id.clone())),
                )
                .disabled(account.status.is_some()),
            );
        }
        if let ArcAccount::Fixed(id) = selected
            && !integration
                .connections
                .iter()
                .any(|account| &account.id == id)
        {
            rows = rows.child(
                text(copy(
                    "The fixed account is missing. Choose another account.",
                    "Закреплённый аккаунт отсутствует. Выберите другой аккаунт.",
                ))
                .font(UI_SMALL)
                .color(p.warning),
            );
        }
    }
    session_view::scroller::scroller("arc-fixed-accounts-scroll").build::<App>(
        p,
        col().w_full().max_h(300.0).min_h(0.0),
        rows,
    )
}

fn choice(
    p: &Pal,
    key: String,
    mark: &'static Icon,
    label: &str,
    detail: &str,
    selected: bool,
    action: impl Fn(&mut App) + 'static,
) -> El {
    let accent = p.account_usage_accent();
    row()
        .key(key)
        .role("button")
        .label(if selected {
            format!("{label} {detail} · {}", copy("Selected", "Выбран"))
        } else {
            format!("{label} {detail}")
        })
        .w_full()
        .gap(8.0)
        .padding(8.0)
        .center_y()
        .radius(CONTROL_RADIUS)
        .fill(if selected {
            accent.alpha(0.10)
        } else {
            rune::Color::TRANSPARENT
        })
        .hover(p.hover)
        .focus_inset(p)
        .child(icon(mark, 16.0).color(if selected { accent } else { p.icon_muted }))
        .child(
            text(label.to_owned())
                .font(UI_SMALL)
                .color(p.text)
                .shrink()
                .min_w(0.0)
                .truncate(),
        )
        .child(spacer())
        .child(
            text(detail.to_owned())
                .font(UI_SMALL)
                .color(p.muted)
                .shrink()
                .min_w(0.0)
                .truncate(),
        )
        .children(selected.then(|| icon(&ic::CHECK, 16.0).color(accent)))
        .on_press(action)
}

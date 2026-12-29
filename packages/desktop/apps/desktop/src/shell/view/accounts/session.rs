use std::sync::atomic::{AtomicU64, Ordering};

use opencode_kernel::AppOverlays;
use opencode_kit::servers::ServerKey;
use opencode_ui::{focus::FocusExt, style::CONTROL_RADIUS};
use rune::{El, Tx, col, el, icon, row, spacer, text};

use super::{
    CLOSE, Content, Event, GLYPH, OVERLAY, PANEL, Panel, close, copy, is_open, live, step,
};
use crate::App;
use crate::palette::Pal;
use crate::servers::runtime;
use crate::view::UI_SMALL;

const TRIGGER: &str = "arc-session-account-trigger";
pub(in crate::shell::view) const WIDTH: f32 = 28.0;
const SHARING_METHOD: &str = "chatgpt-token-sharing";
static NEXT_REQUEST: AtomicU64 = AtomicU64::new(1);

pub(super) struct Picker {
    server: ServerKey,
    session: String,
    request: u64,
    state: State,
}

enum State {
    Loading,
    Ready(Option<String>),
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

fn local_server(s: &App, session: &str) -> Option<ServerKey> {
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

fn select(s: &mut App, value: Option<String>) {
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
    change: Option<Option<String>>,
) {
    runtime::with_server_no_snap(s, &server, |s| {
        s.job_async(move |client| async move {
            let response = async {
                if let Some(ref account) = change {
                    client
                        .set_arc_fixed_account(&session, account.as_deref())
                        .await
                        .map_err(|error| error.to_string())?;
                }
                let value = client
                    .arc_fixed_account(&session)
                    .await
                    .map_err(|error| error.to_string())?;
                if let Some(expected) = change
                    && value != expected
                {
                    return Err("The server did not save the selected account.".to_owned());
                }
                Ok(value)
            }
            .await;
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
        State::Ready(selected) => selected.as_deref(),
    };
    let mut rows = col()
        .key("arc-fixed-accounts")
        .w_full()
        .gap(6.0)
        .child(choice(
            p,
            "arc-fixed-primary".to_owned(),
            copy("Follow the primary account", "Использовать основной").to_owned(),
            selected.is_none(),
            |s| select(s, None),
        ));
    if let Some(integration) = live::integration(s) {
        for account in integration.connections.iter().filter(|item| {
            live::is_account(item) && item.method_id.as_deref() == Some(SHARING_METHOD)
        }) {
            let id = account.id.clone();
            rows = rows.child(
                choice(
                    p,
                    format!("arc-fixed-{id}"),
                    account.label.clone(),
                    selected == Some(id.as_str()),
                    move |s| select(s, Some(id.clone())),
                )
                .disabled(account.status.is_some()),
            );
        }
        if selected.is_some_and(|id| {
            !integration
                .connections
                .iter()
                .any(|account| account.id == id)
        }) {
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
    label: String,
    selected: bool,
    action: impl Fn(&mut App) + 'static,
) -> El {
    let accent = p.account_usage_accent();
    row()
        .key(key)
        .role("button")
        .label(label.clone())
        .w_full()
        .gap(8.0)
        .padding(8.0)
        .center_y()
        .radius(CONTROL_RADIUS)
        .border(
            1.0,
            if selected {
                accent.alpha(0.6)
            } else {
                p.border
            },
        )
        .fill(p.layer2)
        .hover(p.hover)
        .focus_inset(p)
        .child(text(label).font(UI_SMALL).color(p.text))
        .child(spacer())
        .children(selected.then(|| {
            text(copy("Selected", "Выбран"))
                .font(UI_SMALL)
                .color(accent)
        }))
        .on_press(action)
}

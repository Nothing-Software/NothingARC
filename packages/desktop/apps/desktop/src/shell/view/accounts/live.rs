use opencode_kit::integration::{Connection, Integration};
use opencode_ui::style::CONTROL_RADIUS;
use rune::{El, col, icon, row, spacer, text};

use super::{GLYPH, copy};
use crate::App;
use crate::palette::Pal;
use crate::view::{UI_MED, UI_SMALL};

pub(super) const OPENAI: &str = "openai";

pub(super) fn integration(s: &App) -> Option<&Integration> {
    s.integrations(None)?
        .iter()
        .find(|integration| integration.id == OPENAI)
        .map(std::sync::Arc::as_ref)
}

pub(super) fn is_account(connection: &Connection) -> bool {
    connection.credential && connection.method == "oauth" && connection.identity.is_none()
}

pub(super) fn is_codex(connection: &Connection) -> bool {
    matches!(
        connection.method_id.as_deref(),
        Some("chatgpt-browser" | "chatgpt-headless")
    )
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn is_sharing(connection: &Connection) -> bool {
    connection.method_id.as_deref() == Some("chatgpt-token-sharing")
}

pub(super) fn list(s: &App, p: &Pal, width: f32, height: f32) -> El {
    let Some(integration) = integration(s) else {
        let message = if s.live() && s.integrations(None).is_none() {
            copy(
                "Account list is unavailable. Reopen to refresh.",
                "Список аккаунтов недоступен. Откройте панель снова для обновления.",
            )
        } else {
            copy(
                "Choose Codex browser or device code for chats and limits.",
                "Для чатов и лимитов выберите Codex browser или Codex device code.",
            )
        };
        return empty(p, message);
    };
    let mut accounts = integration
        .connections
        .iter()
        .filter(|connection| is_account(connection))
        .peekable();
    if accounts.peek().is_none() {
        return empty(
            p,
            copy(
                "Choose Codex browser or device code for chats and limits.",
                "Для чатов и лимитов выберите Codex browser или Codex device code.",
            ),
        );
    }
    // The catalog orders the active connection first. It may also be an API key.
    let primary = integration
        .connections
        .first()
        .filter(|item| is_account(item));
    #[cfg(not(target_arch = "wasm32"))]
    let accounts = {
        let current = accounts
            .clone()
            .find(|item| super::quota::chat::active(s, &item.id));
        current
            .into_iter()
            .chain(accounts.filter(move |item| Some(*item) != current))
    };
    let rows = col()
        .key("arc-connected-accounts")
        .w_full()
        .gap(6.0)
        .children(
            accounts.map(|account| account_row(s, p, account, primary == Some(account), width)),
        );
    session_view::scroller::scroller("arc-connected-accounts-scroll").build::<App>(
        p,
        col().w_full().max_h(height).min_h(0.0),
        rows,
    )
}

fn empty(p: &Pal, message: &'static str) -> El {
    col()
        .w_full()
        .padding(12.0)
        .radius(CONTROL_RADIUS)
        .border(1.0, p.border)
        .fill(p.layer2)
        .child(text(message).font(UI_MED).color(p.text).wrap().w_full())
}

fn account_row(_app: &App, p: &Pal, account: &Connection, primary: bool, width: f32) -> El {
    let accent = p.account_usage_accent();
    #[cfg(not(target_arch = "wasm32"))]
    let (current, failed) = (
        _app.active_session_id().is_some() && super::quota::chat::active(_app, &account.id),
        super::quota::chat::failed(_app, &account.id),
    );
    #[cfg(target_arch = "wasm32")]
    let (current, failed) = (false, false);
    let note = if account.status.is_some() {
        copy("Sign in again", "Требуется повторный вход")
    } else if current {
        copy("Current chat", "В этом чате")
    } else if failed {
        copy("Saved", "Сохранён")
    } else {
        copy("Connected", "Подключён")
    };
    let name = row()
        .gap(8.0)
        .center_y()
        .min_w(0.0)
        .shrink()
        .child(
            icon(
                rune_theme_opencode::provider_icons::named("openai").unwrap_or(&GLYPH),
                20.0,
            )
            .color(p.icon),
        )
        .child(
            col()
                .gap(2.0)
                .min_w(0.0)
                .shrink()
                .child(text(account.label.clone()).font(UI_MED).color(p.text))
                .child(
                    text(if is_codex(account) {
                        "Codex"
                    } else {
                        "ChatGPT"
                    })
                    .font(UI_SMALL)
                    .color(p.muted),
                ),
        );
    let badge = primary.then(|| {
        text(copy("Primary", "Основной"))
            .font(UI_SMALL)
            .color(accent)
    });
    let note = text(note)
        .font(UI_SMALL)
        .color(if account.status.is_some() {
            p.warning
        } else if current {
            accent
        } else {
            p.muted
        });
    let body = if width >= 480.0 {
        row()
            .w_full()
            .gap(10.0)
            .center_y()
            .child(name)
            .child(spacer())
            .child(note)
            .children(badge)
    } else {
        col()
            .w_full()
            .gap(5.0)
            .child(
                row()
                    .w_full()
                    .gap(6.0)
                    .center_y()
                    .child(name)
                    .child(spacer())
                    .children(badge),
            )
            .child(note)
    };
    let card = col()
        .key(format!("arc-connected-{}", account.id))
        .w_full()
        .padding(8.0)
        .radius(CONTROL_RADIUS)
        .fill(p.layer2)
        .border(1.0, if primary { accent.alpha(0.6) } else { p.border })
        .child(body);
    #[cfg(not(target_arch = "wasm32"))]
    if is_codex(account) || is_sharing(account) {
        let card = if is_codex(account) && super::proxy::supported(_app) {
            let id = account.id.clone();
            let name = account.label.clone();
            let account_id = id.clone();
            let account_name = name.clone();
            card.on_secondary_press(move |app: &mut App, _: rune::PointerPress, tx: &mut rune::Tx| {
                super::proxy::assign(app, tx, &id, &name);
            }).child(super::action(p, "arc-account-proxy", copy("Proxy", "Прокси"))
                .key(format!("arc-account-proxy-{account_id}"))
                .on_press(move |app: &mut App, tx: &mut rune::Tx| {
                    super::proxy::assign(app, tx, &account_id, &account_name);
                }))
        } else {
            card
        };
        return card
            .gap(6.0)
            .children(if is_codex(account) {
                super::quota::chat::view(_app, p, &account.id, width)
            } else {
                None
            })
            .children(super::manage::actions(_app, p, account, primary, width));
    }
    card
}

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

pub(super) fn list(s: &App, p: &Pal, width: f32) -> El {
    let Some(integration) = integration(s) else {
        let message = if s.live() && s.integrations(None).is_none() {
            copy(
                "Account list is unavailable. Reopen to refresh.",
                "Список аккаунтов недоступен. Откройте панель снова для обновления.",
            )
        } else {
            copy(
                "No connected ChatGPT accounts",
                "Нет подключённых аккаунтов ChatGPT",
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
                "No connected ChatGPT accounts",
                "Нет подключённых аккаунтов ChatGPT",
            ),
        );
    }
    // The catalog orders the active connection first. It may also be an API key.
    let primary = integration
        .connections
        .first()
        .filter(|item| is_account(item));
    let rows = col()
        .key("arc-connected-accounts")
        .w_full()
        .gap(6.0)
        .children(accounts.map(|account| account_row(p, account, primary == Some(account), width)));
    session_view::scroller::scroller("arc-connected-accounts-scroll").build::<App>(
        p,
        col().w_full().max_h(300.0).min_h(0.0),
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
        .child(text(message).font(UI_MED).color(p.text))
}

fn account_row(p: &Pal, account: &Connection, primary: bool, width: f32) -> El {
    let accent = p.account_usage_accent();
    let note = if account.status.is_some() {
        copy("Sign in again", "Требуется повторный вход")
    } else {
        copy("Remaining quota unavailable", "Остаток квоты недоступен")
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
                .child(text("ChatGPT").font(UI_MED).color(p.text))
                .child(text(account.label.clone()).font(UI_SMALL).color(p.muted)),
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
    col()
        .key(format!("arc-connected-{}", account.id))
        .w_full()
        .padding(8.0)
        .radius(CONTROL_RADIUS)
        .fill(p.layer2)
        .border(1.0, if primary { accent.alpha(0.6) } else { p.border })
        .child(body)
}

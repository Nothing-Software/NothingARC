//! ARC's account surface. Example accounts are confined to explicit fixture launches.

use opencode_kernel::{
    AppOverlays, EscapeLayer, Feature, KernelBuilder, OverlayRegistration, Slot,
};
use opencode_ui::dialog::DialogSize;
use opencode_ui::focus::FocusExt;
use opencode_ui::style::CONTROL_RADIUS;
use rune::{Align, Cx, El, Icon, Side, Tx, col, el, icon, row, spacer, text};
use rune_theme_opencode::icons as ic;

use crate::App;
use crate::palette::Pal;
use crate::view::{UI, UI_MED, UI_SMALL};

mod live;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod models;
#[cfg(not(target_arch = "wasm32"))]
mod manage;
#[cfg(not(target_arch = "wasm32"))]
mod proxy;
mod quota;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use quota::chat::{discover, started};
#[cfg(not(target_arch = "wasm32"))]
mod session;
#[cfg(not(target_arch = "wasm32"))]
pub(super) use session::{WIDTH as COMPOSER_ACCOUNT_WIDTH, composer_button, shows_composer_button};

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn binding_updated(s: &mut App, session_id: Option<&str>) {
    if session_id.is_some() && s.active_session_id() != session_id {
        return;
    }
    let Some(server) = s.live_server_ref().filter(|server| server.is_local()) else {
        return;
    };
    server.invalidate_inflight_gets();
    if s.composer_ext.pickers.open() == Some(opencode_pickers::Kind::Model) {
        models::refresh(s);
    }
    session::reload(s);
    quota::chat::refresh(s);
}

const OVERLAY: &str = "arc.accounts";
const TRIGGER: &str = "arc-accounts-trigger";
const PROFILE: &str = "arc-accounts-profile";
const CLOSE: &str = "arc-accounts-close";

static GLYPH: Icon = Icon {
    name: "arc-accounts",
    view: 16.0,
    body: r#"<path d="M8.25 12.5H2.5v-1a3 3 0 0 1 3-3h1a3 3 0 0 1 2.3 1M10.5 12.5V10m2 2.5V7.5m2 5V5.5" fill="none" stroke="currentColor" stroke-linecap="round"/><circle cx="6" cy="5.25" r="2" fill="none" stroke="currentColor"/>"#,
};

static PANEL: Slot<Panel> = Slot::new();

#[derive(Default)]
enum Panel {
    #[default]
    Closed,
    Open {
        anchor: &'static str,
        content: Content,
    },
}

enum Content {
    Live(quota::State),
    Preview {
        selected: usize,
    },
    #[cfg(not(target_arch = "wasm32"))]
    Session(session::Picker),
}

enum Event {
    Open {
        anchor: &'static str,
        content: Content,
    },
    Select(usize),
    Close,
}

fn step(panel: &mut Panel, event: Event) {
    match event {
        Event::Open { anchor, content } => *panel = Panel::Open { anchor, content },
        Event::Select(index) => {
            if let Panel::Open {
                content: Content::Preview { selected },
                ..
            } = panel
            {
                *selected = index;
            }
        }
        Event::Close => *panel = Panel::Closed,
    }
}

pub(crate) struct AccountsFeature;

impl Feature<App> for AccountsFeature {
    fn id(&self) -> &'static str {
        "arc.accounts"
    }

    fn register(&self, builder: &mut KernelBuilder<App>) {
        builder.register_slot(&PANEL);
        #[cfg(not(target_arch = "wasm32"))]
        builder.register_slot(&quota::LOGIN);
        #[cfg(not(target_arch = "wasm32"))]
        builder.register_slot(&quota::chat::LIMITS);
        #[cfg(not(target_arch = "wasm32"))]
        builder.register_slot(&manage::MANAGE);
        #[cfg(not(target_arch = "wasm32"))]
        proxy::register(builder);
        #[cfg(not(target_arch = "wasm32"))]
        builder
            .schedule(
                crate::tick::stage::INGEST_STREAM,
                "arc.accounts.navigation",
                |app, _, _| {
                    quota::chat::navigation(app);
                    false
                },
            )
            .after("session_viewed.poll");
        builder.register_overlay(
            OverlayRegistration::new(OVERLAY)
                .with_is_open(is_open)
                .with_render(crate::overlays::layer::CHROME_POPUP, view)
                .with_dismiss(close),
        );
        builder.register_escape_layer(EscapeLayer::new(
            "escape.arc-accounts",
            crate::overlays::escape_band::PAGE_POPOVER,
            is_open,
            |s, _, tx| close(s, tx),
        ));
    }
}

fn is_open(s: &App) -> bool {
    matches!(s.kernel.slots.get(&PANEL), Panel::Open { .. })
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn refresh_after_reply(s: &mut App, session: &str) {
    quota::chat::finished(s, session);
    let Panel::Open {
        content: Content::Live(quota::State::Ready { snapshot, .. }),
        ..
    } = s.kernel.slots.get(&PANEL)
    else {
        return;
    };
    if let Some(last) = snapshot.iter().map(|account| account.observed_at()).max()
        && last > 0
        && crate::wall_ms().saturating_sub(last) >= 15_000
    {
        quota::refresh(s);
    }
}

fn toggle(s: &mut App, anchor: &'static str, tx: &mut Tx) {
    if is_open(s) {
        close(s, tx);
        return;
    }
    let content = if crate::flag("--fixture") && matches!(*s.source, crate::app::Source::Fixture) {
        Content::Preview { selected: 0 }
    } else {
        if s.live() {
            s.sync_catalogs(None);
        }
        Content::Live(quota::State::Unavailable)
    };
    step(
        s.kernel.slots.get_mut(&PANEL),
        Event::Open { anchor, content },
    );
    s.on_overlay_opened(OVERLAY, Some(anchor.to_owned()));
    tx.focus(CLOSE, tx.focus_visible());
    #[cfg(not(target_arch = "wasm32"))]
    quota::refresh(s);
    #[cfg(not(target_arch = "wasm32"))]
    quota::chat::refresh(s);
}

fn close(s: &mut App, tx: &mut Tx) {
    let Panel::Open { anchor, content } = s.kernel.slots.get(&PANEL) else {
        return;
    };
    #[cfg(not(target_arch = "wasm32"))]
    if matches!(content, Content::Session(picker) if picker.saving()) || manage::saving(s) {
        return;
    }
    let anchor = *anchor;
    #[cfg(not(target_arch = "wasm32"))]
    if matches!(content, Content::Live(_)) {
        quota::chat::close(s);
    }
    #[cfg(not(target_arch = "wasm32"))]
    manage::reset(s);
    step(s.kernel.slots.get_mut(&PANEL), Event::Close);
    s.on_overlay_closed(OVERLAY);
    tx.return_focus(anchor, tx.focus_visible());
}

fn copy(en: &'static str, ru: &'static str) -> &'static str {
    if opencode_i18n::locale().id() == "ru" {
        ru
    } else {
        en
    }
}

pub(super) fn title_button(s: &App, p: &Pal, show_label: bool) -> El {
    let caption = copy("Show Accounts & Usages", "Аккаунты и использование");
    let open = is_open(s);
    row()
        .key(TRIGGER)
        .role("button")
        .label_static(caption)
        .help(caption)
        .expanded(open)
        .no_window_drag()
        .h(28.0)
        .px(8.0)
        .gap(6.0)
        .center_y()
        .radius(CONTROL_RADIUS)
        .fill(if open {
            p.pressed
        } else {
            rune::Color::TRANSPARENT
        })
        .hover(p.hover)
        .focus_inset(p)
        .child(icon(&GLYPH, 16.0).color(p.icon_muted))
        .children(show_label.then(|| text(caption).font(UI_SMALL).color(p.text)))
        .on_press(|s: &mut App, tx: &mut Tx| toggle(s, TRIGGER, tx))
}

pub(super) fn profile_button(p: &Pal) -> El {
    let label = copy("Local profile", "Локальный профиль");
    row()
        .key(PROFILE)
        .role("button")
        .label_static(label)
        .help(copy("Accounts and usage", "Аккаунты и использование"))
        .w_full()
        .mt(8.0)
        .px(8.0)
        .h(34.0)
        .gap(7.0)
        .center_y()
        .radius(CONTROL_RADIUS)
        .border(1.0, p.border)
        .fill(p.layer2)
        .hover(p.hover)
        .focus_inset(p)
        .child(
            el().size(21.0, 21.0)
                .radius(10.5)
                .center()
                .fill(p.pressed)
                .child(
                    text("ARC")
                        .font(rune::TextStyle::new(8.0, 600.0))
                        .color(p.text),
                ),
        )
        .child(text(label).font(UI_SMALL).color(p.text))
        .child(spacer())
        .child(icon(&GLYPH, 16.0).color(p.icon_muted))
        .on_press(|s: &mut App, tx: &mut Tx| toggle(s, PROFILE, tx))
}

fn view(s: &App, cx: &mut Cx<App>) -> Vec<El> {
    let Panel::Open { anchor, content } = s.kernel.slots.get(&PANEL) else {
        return Vec::new();
    };
    let p = crate::palette::pal(s.dark(cx));
    let window_width = rune::memo::layout_with("window", |r| r[2]).unwrap_or(f32::INFINITY);
    #[cfg(not(target_arch = "wasm32"))]
    let in_composer = matches!(content, Content::Session(_));
    #[cfg(target_arch = "wasm32")]
    let in_composer = false;
    let width = if in_composer {
        DialogSize::Normal.width(window_width).min(386.0)
    } else {
        DialogSize::Large.width(window_width)
    }
    .max(196.0);
    let heading = if in_composer {
        copy("Chat account", "Аккаунт чата")
    } else {
        copy("Accounts and usage", "Аккаунты и использование")
    };
    let close_label = copy("Close accounts", "Закрыть панель аккаунтов");
    let header = row()
        .w_full()
        .gap(6.0)
        .center_y()
        .child(text(heading).font(UI_MED).color(p.text))
        .child(spacer());
    #[cfg(not(target_arch = "wasm32"))]
    let header = header.children((!in_composer && proxy::supported(s)).then(|| {
        action(&p, "arc-open-proxies", copy("Proxies", "Прокси")).on_press(proxy::open)
    }));
    let header = header
        .child(
            el().key(CLOSE)
                .role("button")
                .label_static(close_label)
                .help(close_label)
                .size(24.0, 24.0)
                .center()
                .radius(CONTROL_RADIUS)
                .hover(p.hover)
                .focus_inset(&p)
                .child(icon(&ic::CLOSE, 14.0).color(p.icon_muted))
                .on_press(close),
        );
    #[cfg(not(target_arch = "wasm32"))]
    let management = manage::view(s, &p);
    #[cfg(target_arch = "wasm32")]
    let management: Option<El> = None;
    let managing = management.is_some();
    let (subtitle, body) = match (content, management) {
        (Content::Live(_), Some(body)) => {
            (copy("Account management", "Управление аккаунтами"), body)
        }
        (Content::Live(usage), None) => {
            let profiles = quota::view(s, &p, usage, width);
            #[cfg(not(target_arch = "wasm32"))]
            let notice = quota::chat::notice(s, &p);
            #[cfg(target_arch = "wasm32")]
            let notice: Option<El> = None;
            let height = rune::memo::layout_with("window", |r| r[3]).unwrap_or(640.0);
            let reserved = if profiles.is_some() { 480.0 } else { 190.0 };
            let extra = if notice.is_some() { 48.0 } else { 0.0 };
            let available = (height - reserved - extra).clamp(150.0, 500.0);
            (
                copy("Current local profile", "Текущий локальный профиль"),
                col()
                    .w_full()
                    .gap(8.0)
                    .children(notice)
                    .child(live::list(s, &p, width, available))
                    .children(profiles),
            )
        }
        (Content::Preview { selected }, _) => (
            copy(
                "Choose an account for the session · Sample data",
                "Выберите аккаунт для сессии · Демоданные",
            ),
            col()
                .w_full()
                .gap(6.0)
                .child(preview_row(&p, 0, *selected == 0, width))
                .child(preview_row(&p, 1, *selected == 1, width)),
        ),
        #[cfg(not(target_arch = "wasm32"))]
        (Content::Session(picker), _) => ("", session::view(s, &p, picker)),
    };
    let connect = action(
        &p,
        "arc-account-connect",
        copy("Add account", "Добавить аккаунт"),
    );
    let connect = if matches!(content, Content::Live(_)) && s.live() {
        connect.on_press(|s: &mut App, tx: &mut Tx| {
            close(s, tx);
            s.open_connect(Some(live::OPENAI), true, tx);
        })
    } else {
        connect.disabled(true).opacity(0.55)
    };
    let providers = action(
        &p,
        "arc-account-settings",
        copy("Provider settings", "Настройки провайдеров"),
    )
    .on_press(|s: &mut App, tx: &mut Tx| {
        close(s, tx);
        s.open_settings_at(crate::settings::pages::Page::Providers);
    });
    let secondary = match content {
        Content::Live(_)
            if live::integration(s)
                .is_some_and(|entry| entry.connections.iter().any(live::is_account)) =>
        {
            action(
                &p,
                "arc-account-manage",
                copy("Manage accounts", "Управление аккаунтами"),
            )
            .on_press(|s: &mut App, tx: &mut Tx| {
                close(s, tx);
                s.open_connect_accounts(live::OPENAI, true, tx);
            })
        }
        Content::Live(_) => providers,
        Content::Preview { .. } => action(
            &p,
            "arc-account-limits",
            copy("Manage limits", "Управление лимитами"),
        )
        .disabled(true)
        .opacity(0.55),
        #[cfg(not(target_arch = "wasm32"))]
        Content::Session(_) => el(),
    };
    let footer = if width >= 390.0 {
        row()
            .w_full()
            .center_y()
            .gap(6.0)
            .child(connect)
            .child(spacer())
            .child(secondary)
    } else {
        col().w_full().gap(6.0).child(connect).child(secondary)
    };
    let popup = col()
        .key(OVERLAY)
        .role("dialog")
        .label_static(heading)
        .anchored(
            *anchor,
            if *anchor == PROFILE || in_composer {
                Side::Top
            } else {
                Side::Bottom
            },
            Align::Start,
            4.0,
        )
        .w(width)
        .gap(8.0)
        .padding(10.0)
        .radius(CONTROL_RADIUS)
        .fill(p.bg_base)
        .border(1.0, p.border)
        .on_press(|_: &mut App| {})
        .child(header)
        .children((!subtitle.is_empty()).then(|| text(subtitle).font(UI_SMALL).color(p.muted)))
        .child(body)
        .children((!in_composer && !managing).then_some(footer));
    let scrim = el()
        .key("arc-accounts-dismiss")
        .a11y_hidden()
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .on_press(close);
    vec![scrim, popup]
}

fn action(p: &Pal, key: &'static str, caption: &'static str) -> El {
    action_frame(p, key)
        .label_static(caption)
        .child(text(caption).font(UI_SMALL).color(p.text))
}

fn action_frame(p: &Pal, key: &'static str) -> El {
    row()
        .key(key)
        .role("button")
        .h(28.0)
        .px(8.0)
        .center_y()
        .radius(CONTROL_RADIUS)
        .border(1.0, p.border)
        .fill(p.layer2)
        .hover(p.hover)
        .focus_inset(p)
}

fn preview_row(p: &Pal, index: usize, selected: bool, width: f32) -> El {
    let accent = p.account_usage_accent();
    let (kind, handle, five_hours, week) = if index == 0 {
        (copy("Personal", "Личный"), "@alex.demo", 30, 23)
    } else {
        (copy("Work", "Рабочий"), "@alex.work.demo", 10, 9)
    };
    let status = if selected {
        copy("Selected", "Выбран")
    } else {
        copy("Connected", "Подключён")
    };
    let flag = el()
        .size(14.0, 14.0)
        .radius(7.0)
        .center()
        .border(1.0, if selected { accent } else { p.muted })
        .children(selected.then(|| el().size(6.0, 6.0).radius(3.0).fill(accent)));
    let provider = row()
        .gap(8.0)
        .center_y()
        .child(icon(&GLYPH, 21.0).color(p.icon))
        .child(
            col()
                .gap(2.0)
                .child(text("ChatGPT").font(UI_MED).color(p.text))
                .child(text(kind).font(UI_SMALL).color(p.muted)),
        );
    let identity = col()
        .gap(2.0)
        .child(
            text(copy("Alex Smith", "Алекс Смирнов"))
                .font(UI)
                .color(p.text),
        )
        .child(text(handle).font(UI_SMALL).color(p.muted));
    let quota = col()
        .gap(5.0)
        .grow(1.0)
        .child(quota_bar(p, copy("5 hr", "5 ч"), five_hours))
        .child(quota_bar(p, copy("Weekly", "Неделя"), week));
    let marker = row()
        .gap(6.0)
        .center_y()
        .children((width >= 420.0).then(|| {
            text(status)
                .font(UI_SMALL)
                .color(if selected { accent } else { p.muted })
        }))
        .child(flag);
    let content = if width >= 520.0 {
        row()
            .w_full()
            .gap(12.0)
            .center_y()
            .child(provider.w(108.0))
            .child(el().w(1.0).h(28.0).fill(p.border))
            .child(identity.w(128.0))
            .child(quota)
            .child(marker.w(94.0))
    } else {
        col()
            .w_full()
            .gap(6.0)
            .child(
                row()
                    .w_full()
                    .center_y()
                    .child(provider)
                    .child(spacer())
                    .child(marker),
            )
            .child(quota)
    };
    col()
        .key(if index == 0 {
            "arc-preview-personal"
        } else {
            "arc-preview-work"
        })
        .role("button")
        .label(format!("ChatGPT · {kind} · {status}"))
        .w_full()
        .padding(8.0)
        .radius(CONTROL_RADIUS)
        .border(
            1.0,
            if selected {
                accent.alpha(0.6)
            } else {
                p.border
            },
        )
        .fill(if selected { p.pressed } else { p.layer2 })
        .hover(p.hover)
        .focus_inset(p)
        .child(content)
        .on_press(move |s: &mut App| step(s.kernel.slots.get_mut(&PANEL), Event::Select(index)))
}

fn quota_bar(p: &Pal, window: &str, remaining: u8) -> El {
    let percent = format!("{remaining}%");
    row()
        .w_full()
        .gap(6.0)
        .center_y()
        .child(
            text(window.to_owned())
                .font(UI_SMALL)
                .color(p.muted)
                .w(64.0),
        )
        .child(
            row()
                .h(6.0)
                .grow(1.0)
                .radius(3.0)
                .fill(p.pressed)
                .child(
                    el().h(6.0)
                        .grow(f32::from(remaining))
                        .radius(3.0)
                        .fill(p.account_usage_accent()),
                )
                .child(el().grow(f32::from(100 - remaining))),
        )
        .child(text(percent).font(UI_SMALL).color(p.text).w(32.0))
}

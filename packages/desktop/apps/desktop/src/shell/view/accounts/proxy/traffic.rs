use std::collections::BTreeMap;
use std::time::{Duration, SystemTime};

use opencode_kit::client::{ArcProxyInventory, ArcProxyTraffic};
use rune::{El, col, row, text};

use super::{Job, Period, action, copy, dispatch, live};
use crate::App;
use crate::palette::Pal;
use crate::view::{UI_MED, UI_SMALL};

#[derive(Default)]
struct Totals {
    sent: u64,
    received: u64,
    connected: u64,
    failed: u64,
    last_connected: i64,
}

pub(super) fn view(
    app: &App,
    p: &Pal,
    inventory: &ArcProxyInventory,
    period: Period,
    records: &[ArcProxyTraffic],
) -> El {
    let mut groups = BTreeMap::<(&str, &str), Totals>::new();
    for record in records {
        let total = groups
            .entry((&record.proxy_id, &record.account))
            .or_default();
        total.sent += record.sent;
        total.received += record.received;
        total.connected += record.connected;
        total.failed += record.failed;
        total.last_connected = total.last_connected.max(record.last_connected);
    }
    let sent = groups.values().map(|total| total.sent).sum::<u64>();
    let received = groups.values().map(|total| total.received).sum::<u64>();
    col()
        .w_full()
        .gap(8.0)
        .child(
            row()
                .w_full()
                .gap(6.0)
                .flex_wrap()
                .child(
                    action(p, "arc-proxy-profiles", copy("Proxies", "Прокси"))
                        .on_press(|app: &mut App| dispatch(app, Job::List)),
                )
                .children(
                    [
                        (Period::Day, copy("Today", "Сегодня")),
                        (Period::Week, copy("7 days", "7 дней")),
                        (Period::Month, copy("30 days", "30 дней")),
                    ]
                    .into_iter()
                    .map(|(value, label)| {
                        action(p, "arc-proxy-period", label)
                            .key(format!("arc-proxy-{}", value.key()))
                            .disabled(value == period)
                            .on_press(move |app: &mut App| dispatch(app, Job::Traffic(value)))
                    }),
                )
                .child(
                    action(p, "arc-proxy-refresh", copy("Refresh", "Обновить"))
                        .on_press(move |app: &mut App| dispatch(app, Job::Traffic(period))),
                ),
        )
        .child(
            text(format!(
                "{}: {} ↑ · {} ↓ · {} {}",
                copy("Total", "Всего"),
                bytes(sent),
                bytes(received),
                bytes(sent + received),
                copy("combined", "суммарно")
            ))
            .font(UI_MED)
            .color(p.text)
            .wrap(),
        )
        .children(groups.into_iter().map(|((proxy, account), total)| {
            let name = inventory
                .profiles
                .iter()
                .find(|item| item.id == proxy)
                .map_or(proxy, |item| &item.name);
            let account = live::integration(app)
                .and_then(|entry| entry.connections.iter().find(|item| item.id == account))
                .map_or(
                    if account.is_empty() {
                        copy("Sign-in / checks", "Вход / проверка")
                    } else {
                        account
                    },
                    |item| &item.label,
                );
            col()
                .w_full()
                .gap(4.0)
                .padding(8.0)
                .fill(p.layer2)
                .child(
                    text(format!("{name} · {account}"))
                        .font(UI_MED)
                        .color(p.text)
                        .wrap(),
                )
                .child(
                    text(format!(
                        "{} ↑ · {} ↓ · {} · {}: {} · {}: {}",
                        bytes(total.sent),
                        bytes(total.received),
                        bytes(total.sent + total.received),
                        copy("Connections", "Соединения"),
                        total.connected,
                        copy("Errors", "Ошибки"),
                        total.failed
                    ))
                    .font(UI_SMALL)
                    .color(p.muted)
                    .wrap(),
                )
                .children(ago(total.last_connected).map(|minutes| {
                    text(format!(
                        "{}: {minutes} {}",
                        copy("Last connection", "Последнее соединение"),
                        copy("min ago", "мин. назад")
                    ))
                    .font(UI_SMALL)
                    .color(p.muted)
                }))
        }))
}

fn ago(epoch_ms: i64) -> Option<u64> {
    let epoch = u64::try_from(epoch_ms).ok().filter(|value| *value > 0)?;
    let instant = SystemTime::UNIX_EPOCH.checked_add(Duration::from_millis(epoch))?;
    Some(instant.elapsed().ok()?.as_secs() / 60)
}

fn bytes(count: u64) -> String {
    if count >= 1_000_000_000 {
        format!("{:.2} {}", count as f64 / 1_000_000_000.0, copy("GB", "ГБ"))
    } else {
        format!("{:.2} {}", count as f64 / 1_000_000.0, copy("MB", "МБ"))
    }
}

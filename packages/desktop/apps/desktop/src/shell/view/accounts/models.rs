//! Account-specific view of the shared model catalog, scoped to the current picker.
use std::sync::atomic::{AtomicU64, Ordering};

use opencode_kit::client::{ArcAccount, Server};
use opencode_pickers::{Kind, ModelAccess, PickerHost, presets};
use rune::Tx;

use super::{copy, live};
use crate::App;

pub(crate) fn refresh(app: &mut App) {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    app.composer_ext.pickers.clear_items_cache();
    if !app
        .live_server_ref()
        .is_some_and(|server| server.is_local())
    {
        app.composer_ext.pickers.access = None;
        return;
    }
    let request = NEXT.fetch_add(1, Ordering::Relaxed);
    let session = app.active_session_id().map(str::to_owned);
    app.composer_ext.pickers.access = Some(ModelAccess {
        request,
        provider: live::OPENAI.into(),
        notice: Some(copy("Checking Codex models…", "Проверяем модели Codex…")),
        ..Default::default()
    });
    app.job_async(move |client| async move {
        let result = read(&client, session.as_deref()).await;
        Box::new(move |app: &mut App, _: &mut Tx| {
            if app.composer_ext.pickers.access.as_ref().map(|a| a.request) != Some(request) {
                return;
            }
            if app.active_session_id() != session.as_deref() {
                app.composer_ext.pickers.access = None;
                if app.composer_ext.pickers.open() == Some(Kind::Model) {
                    refresh(app);
                }
                return;
            }
            app.composer_ext.pickers.clear_items_cache();
            app.composer_ext.pickers.access = result.unwrap_or_else(|_| Some(unavailable()));
            let pk = &app.composer_ext.pickers;
            if pk.open() == Some(Kind::Model)
                && app.picker_uses_presets()
                && pk.preset_menu.active.is_empty()
                && pk.search.text.is_empty()
            {
                presets::actions::init_open(app);
            }
        }) as crate::jobs::Apply
    });
}

fn unavailable() -> ModelAccess {
    ModelAccess {
        provider: live::OPENAI.into(),
        notice: Some(copy(
            "Couldn’t verify all Codex models · Retry",
            "Часть моделей Codex не проверена · Повторить",
        )),
        ..Default::default()
    }
}

async fn read(client: &Server, session: Option<&str>) -> Result<Option<ModelAccess>, ()> {
    let choice = match session {
        Some(id) => client.arc_account(id).await.map_err(|_| ())?,
        None => ArcAccount::Primary,
    };
    let entry = client
        .integration(live::OPENAI, None)
        .await
        .map_err(|_| ())?;
    let accounts = entry.connections;
    let selected = match &choice {
        ArcAccount::Primary => accounts.first(),
        ArcAccount::Fixed(id) => Some(accounts.iter().find(|item| item.id == *id).ok_or(())?),
        ArcAccount::Auto(_) => None,
    };
    if !matches!(choice, ArcAccount::Auto(_)) && !selected.is_some_and(live::is_codex) {
        return Ok(None);
    }
    let eligible: Vec<_> = accounts
        .iter()
        .filter(|item| live::is_account(item) && live::is_codex(item))
        .filter(|item| selected.is_none_or(|account| account.id == item.id))
        .collect();
    if eligible.is_empty() {
        return Err(());
    }
    let mut catalog = client.codex_models().await.ok_or(())?;
    let mut access = unavailable();
    let complete = eligible
        .iter()
        .all(|item| matches!(catalog.get(&item.id), Some(Some(_))));
    let label = complete && eligible.len() > 1;
    for account in eligible {
        let Some(Some(ids)) = catalog.remove(&account.id) else {
            continue;
        };
        for id in ids {
            access
                .models
                .entry(format!("{}:{id}", live::OPENAI))
                .and_modify(|owner| *owner = None)
                .or_insert_with(|| label.then(|| account.label.clone()));
        }
    }
    if complete {
        access.notice = access.models.is_empty().then(|| {
            copy(
                "No available Codex models · Retry",
                "Нет доступных моделей Codex · Повторить",
            )
        });
    }
    Ok(Some(access))
}

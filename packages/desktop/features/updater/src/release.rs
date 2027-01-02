//! Rune verifies the selected target, checks its sequence and hashes the payload.
//! ARC owns the feed identity, allowed download locations and the fX.Y.Z ordering.
use rune_update::feed::{
    CheckCtx, Feed, FeedOutcome, StaticJsonFeed, VersionPolicy, is_loopback_http,
};
use rune_update::model::UpdateError;

pub(crate) const MANIFEST: &str =
    "https://github.com/Nothing-Software/NothingARC/releases/latest/download/latest.json";

pub(crate) fn public_key() -> Option<[u8; 32]> {
    let hex = option_env!("ARC_UPDATE_PUBLIC_KEY")?;
    if hex.len() != 64 || !hex.is_ascii() {
        return None;
    }
    let mut key = [0; 32];
    for (i, byte) in key.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).ok()?;
    }
    Some(key)
}

pub fn configured() -> bool {
    if public_key().is_none() {
        return false;
    }
    if cfg!(debug_assertions) {
        return crate::config::debug_feed().is_some();
    }
    if option_env!("OPENCODE_RUNE_BUILD_CHANNEL") != Some("stable") {
        return false;
    }
    (cfg!(windows) && !crate::windows::EXPECTED_PUBLISHER.is_empty())
        || (cfg!(target_os = "macos")
            && option_env!("ARC_MAC_TEAM_ID").is_some_and(|id| !id.is_empty()))
}

pub(crate) fn allowed(url: &str) -> bool {
    if cfg!(debug_assertions) {
        return is_loopback_http(url)
            && crate::config::debug_feed().is_some_and(|feed| {
                url::Url::parse(&feed).is_ok_and(|base| {
                    url::Url::parse(url).is_ok_and(|u| u.origin() == base.origin())
                })
            });
    }
    url::Url::parse(url).is_ok_and(|u| {
        u.as_str()
            .starts_with("https://github.com/Nothing-Software/NothingARC/releases/")
    })
}

pub(crate) fn allowed_redirect(url: &str) -> bool {
    allowed(url)
        || url.starts_with("https://release-assets.githubusercontent.com/")
        || url.starts_with("https://objects.githubusercontent.com/")
}

fn version(value: &str) -> Result<[u32; 3], UpdateError> {
    let invalid = || UpdateError::format("expected an ARC version such as f2.7.3");
    let mut parts = value.strip_prefix('f').ok_or_else(invalid)?.split('.');
    let mut numbers = [0; 3];
    for n in &mut numbers {
        let part = parts.next().ok_or_else(invalid)?;
        *n = part.parse().map_err(|_| invalid())?;
        if n.to_string() != part {
            return Err(invalid());
        }
    }
    if parts.next().is_some() {
        return Err(invalid());
    }
    Ok(numbers)
}

pub(crate) struct ArcFeed(StaticJsonFeed);

impl ArcFeed {
    pub(crate) fn new(url: &str) -> Self {
        Self(
            StaticJsonFeed::new(url)
                .with_id("nothing-arc")
                .with_expected_identity("nothing-arc", "desktop", "stable")
                .with_require_rollout_percent(true)
                .with_version_policy(VersionPolicy::Different),
        )
    }
}

impl Feed for ArcFeed {
    fn id(&self) -> &str {
        self.0.id()
    }

    fn check(&self, ctx: &CheckCtx<'_>) -> Result<FeedOutcome, UpdateError> {
        let result = self.0.check(ctx)?;
        if let FeedOutcome::Available(candidate) = &result {
            if version(&candidate.offer.version)? <= version(ctx.current_version)? {
                return Ok(FeedOutcome::UpToDate);
            }
            if !candidate
                .offer
                .payload
                .as_ref()
                .is_some_and(|payload| allowed(&payload.url))
            {
                return Err(UpdateError::verification("unexpected ARC release URL"));
            }
        }
        Ok(result)
    }
}

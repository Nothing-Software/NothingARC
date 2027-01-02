//! A profile directory is the stable local account ID. New logins get a fresh
//! keyring namespace until Codex confirms the same user and workspace.
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

const MARKER: &str = "account";
pub(super) const MAX_ACCOUNTS: usize = 16;

#[derive(Clone, Deserialize, Eq, PartialEq, Serialize)]
pub(super) struct Identity {
    pub user: String,
    pub workspace: String,
}

#[derive(Clone, Deserialize, Eq, PartialEq, Serialize)]
pub(super) struct Account {
    pub email: String,
    pub identity: Identity,
}

#[derive(Clone, Deserialize, Eq, PartialEq, Serialize)]
struct Registration {
    account: Account,
    // Legacy profiles kept Codex state in the directory containing the marker.
    home: Option<String>,
}

#[derive(Clone, Eq, PartialEq)]
enum Binding {
    Legacy(String),
    Verified(Registration),
}

#[derive(Clone, Eq, PartialEq)]
pub(super) struct Profile {
    pub directory: PathBuf,
    binding: Binding,
}

pub(super) fn label(value: &str) -> Option<String> {
    let value = value.trim();
    (!value.is_empty() && value.len() <= 254 && !value.chars().any(char::is_control))
        .then(|| value.to_owned())
}

fn valid_id(value: &str) -> bool {
    value.len() == 32 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

pub(super) fn create(root: &Path) -> Option<PathBuf> {
    fs::create_dir_all(root).ok()?;
    let mut id = [0; 16];
    getrandom::fill(&mut id).ok()?;
    let profile = root.join(format!("{:032x}", u128::from_le_bytes(id)));
    fs::create_dir(&profile).ok()?;
    Some(profile)
}

pub(super) fn list(root: &Path) -> Vec<Profile> {
    let mut profiles: Vec<_> = fs::read_dir(root)
        .into_iter()
        .flatten()
        .filter_map(|entry| Profile::load(entry.ok()?.path()))
        .take(MAX_ACCOUNTS)
        .collect();
    profiles.sort_by(|a, b| a.email().cmp(b.email()).then(a.directory.cmp(&b.directory)));
    profiles
}

impl Profile {
    fn load(directory: PathBuf) -> Option<Self> {
        if !valid_id(directory.file_name()?.to_str()?)
            || !fs::symlink_metadata(&directory).ok()?.is_dir()
        {
            return None;
        }
        let marker = directory.join(MARKER);
        let meta = fs::symlink_metadata(&marker).ok()?;
        if !meta.is_file() || meta.len() > 4096 {
            return None;
        }
        let raw = fs::read_to_string(marker).ok()?;
        let binding = if raw.starts_with('{') {
            let saved: Registration = serde_json::from_str(&raw).ok()?;
            label(&saved.account.email)?;
            if let Some(home) = &saved.home
                && (!valid_id(home) || !fs::symlink_metadata(directory.join(home)).ok()?.is_dir())
            {
                return None;
            }
            Binding::Verified(saved)
        } else {
            Binding::Legacy(label(&raw)?)
        };
        Some(Self { directory, binding })
    }

    pub fn id(&self) -> &str {
        self.directory
            .file_name()
            .and_then(|name| name.to_str())
            .expect("validated profile ID")
    }

    pub fn email(&self) -> &str {
        match &self.binding {
            Binding::Legacy(email) => email,
            Binding::Verified(saved) => &saved.account.email,
        }
    }

    pub fn identity(&self) -> Option<&Identity> {
        match &self.binding {
            Binding::Legacy(_) => None,
            Binding::Verified(saved) => Some(&saved.account.identity),
        }
    }

    pub fn home(&self) -> PathBuf {
        if let Binding::Verified(saved) = &self.binding
            && let Some(home) = &saved.home
        {
            return self.directory.join(home);
        }
        self.directory.clone()
    }

    pub fn current(&self) -> bool {
        Self::load(self.directory.clone()).as_ref() == Some(self)
    }

    pub fn remove(&self) -> Option<()> {
        fs::remove_file(self.directory.join(MARKER)).ok()
    }

    pub fn verify(&mut self, account: &Account) -> bool {
        if let Some(identity) = self.identity() {
            return identity == &account.identity;
        }
        // Learn identity only from the original profile, never from a fresh login.
        if self.email() != account.email || !self.current() {
            return false;
        }
        let saved = Registration {
            account: account.clone(),
            home: None,
        };
        if write(&self.directory, &saved).is_some() {
            self.binding = Binding::Verified(saved);
        }
        true
    }
}

pub(super) fn commit(
    root: &Path,
    target: Option<&Profile>,
    home: &Path,
    account: Account,
) -> Option<()> {
    let profiles = list(root);
    if let Some(previous) = target {
        if !previous.current()
            || previous.identity()? != &account.identity
            || home.parent()? != previous.directory
        {
            return None;
        }
        return write(
            &previous.directory,
            &Registration {
                account,
                home: Some(home.file_name()?.to_str()?.to_owned()),
            },
        );
    }
    if profiles.len() >= MAX_ACCOUNTS
        || profiles
            .iter()
            .any(|p| p.identity() == Some(&account.identity))
    {
        return None;
    }
    write(
        home,
        &Registration {
            account,
            home: None,
        },
    )
}

fn write(directory: &Path, registration: &Registration) -> Option<()> {
    let bytes = serde_json::to_vec(registration).ok()?;
    if bytes.len() > 4096 {
        return None;
    }
    let pending = directory.join("account.pending");
    fs::write(&pending, bytes).ok()?;
    fs::rename(pending, directory.join(MARKER)).ok()
}

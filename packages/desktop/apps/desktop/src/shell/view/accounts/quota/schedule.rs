//! Local Codex quota reads. List revisions and per-account requests have independent lifetimes.
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};

use opencode_kit::client::CodexLimits;

const ACTIVE: i64 = 60_000;
const BACKGROUND: i64 = 300_000;
const COOLDOWN: i64 = 15_000;
static NEXT: AtomicU64 = AtomicU64::new(1);

#[derive(Default)]
pub(in super::super) struct Batch {
    pub(super) accounts: HashMap<String, Card>,
    pub(super) session: Option<String>,
    pub(super) selection: Selection,
    pub(super) running: HashMap<String, String>,
    pending: HashSet<String>,
    listing: Listing,
    queue: VecDeque<String>,
    wake: Option<i64>,
}

#[derive(Default)]
pub(super) enum Selection {
    #[default]
    Loading,
    Primary(Option<String>),
    Auto(Option<String>),
    Fixed(String),
    Missing,
    Failed,
}

impl Selection {
    pub(super) fn account(&self) -> Option<&str> {
        match self {
            Self::Primary(id) | Self::Auto(id) => id.as_deref(),
            Self::Fixed(id) => Some(id),
            _ => None,
        }
    }
}

#[derive(Default)]
enum Listing {
    #[default]
    Idle,
    Loading(u64),
    Ready,
    Failed,
}

#[derive(Default)]
pub(super) struct Card {
    pub last: Option<CodexLimits>,
    pub state: State,
    failures: u32,
    used: bool,
}

#[derive(Default)]
pub(super) enum State {
    #[default]
    Empty,
    Reading(u64),
    Ready,
    Failed(i64),
    SignedOut,
}

impl Card {
    fn due(&self, active: bool) -> Option<i64> {
        match self.state {
            State::Reading(_) | State::SignedOut => None,
            State::Empty => Some(0),
            State::Failed(retry) => Some(retry),
            State::Ready => {
                let last = self.last.as_ref()?;
                let period = match (self.used, active) {
                    (true, _) => COOLDOWN,
                    (_, true) => ACTIVE,
                    _ => BACKGROUND,
                };
                let reset = last
                    .windows
                    .iter()
                    .filter_map(|w| w.resets_at)
                    .filter(|&time| time > last.observed_at)
                    .min();
                let next = last.observed_at.saturating_add(period);
                Some(reset.map_or(next, |time| next.min(time)))
            }
        }
    }

    pub fn stale(&self, active: bool, now: i64) -> bool {
        !matches!(self.state, State::Ready) || self.due(active).is_some_and(|at| at <= now)
    }
}

pub(super) struct Inventory {
    pub selection: Selection,
    pub accounts: Vec<(String, bool, Option<CodexLimits>)>,
}

pub(super) enum Event {
    Discover(Option<String>, Option<String>),
    Listed(u64, Option<Inventory>),
    Priority(String),
    Used(String),
    Read(u64, String, Option<CodexLimits>),
    Timer(i64),
    Close,
}

pub(super) enum Job {
    List(u64, Option<String>),
    Read(u64, String),
    Schedule(i64),
    Store(CodexLimits),
    Forget(String),
}

impl Batch {
    pub(super) fn unavailable(&self) -> bool {
        matches!(self.listing, Listing::Failed | Listing::Ready)
    }

    fn enqueue(&mut self, id: &str, priority: bool) {
        let Some(card) = self.accounts.get(id) else {
            return;
        };
        if matches!(card.state, State::Reading(_) | State::SignedOut) {
            return;
        }
        self.queue.retain(|other| other != id);
        if priority {
            self.queue.push_front(id.to_owned());
        } else {
            self.queue.push_back(id.to_owned());
        }
    }

    fn fill(&mut self, jobs: &mut Vec<Job>) {
        let reading = self
            .accounts
            .values()
            .filter(|card| matches!(card.state, State::Reading(_)))
            .count();
        for _ in reading..2 {
            let Some(id) = self.queue.pop_front() else {
                break;
            };
            let Some(card) = self.accounts.get_mut(&id) else {
                continue;
            };
            let request = NEXT.fetch_add(1, Ordering::Relaxed);
            card.state = State::Reading(request);
            card.used = false;
            jobs.push(Job::Read(request, id));
        }
    }

    fn timer(&mut self, open: bool, now: i64, jobs: &mut Vec<Job>) {
        if matches!(self.listing, Listing::Loading(_)) || !self.queue.is_empty() {
            return;
        }
        let next = self
            .accounts
            .iter()
            .filter(|(_, card)| open || card.used)
            .filter_map(|(id, card)| card.due(Some(id.as_str()) == self.selection.account()))
            .min();
        if !open && next.is_none() && self.pending.is_empty() {
            return;
        }
        let at = if matches!(self.listing, Listing::Failed) {
            now + ACTIVE
        } else {
            next.unwrap_or(now + ACTIVE).max(now + 1000)
        };
        if self.wake.is_none_or(|old| old > at) {
            self.wake = Some(at);
            jobs.push(Job::Schedule(at));
        }
    }
}

pub(super) fn step(batch: &mut Batch, event: Event, open: bool, now: i64) -> Vec<Job> {
    let mut jobs = Vec::new();
    match event {
        Event::Discover(session, changed) => {
            if let Some(id) = changed
                && let Some(card) = batch.accounts.get_mut(&id)
            {
                // Invalidate only the replaced grant. Its previous completion no longer matches.
                card.state = State::Empty;
                card.failures = 0;
            }
            if batch.session != session {
                batch.selection = Selection::Loading;
            }
            batch.session.clone_from(&session);
            let request = NEXT.fetch_add(1, Ordering::Relaxed);
            batch.listing = Listing::Loading(request);
            jobs.push(Job::List(request, session));
        }
        Event::Listed(request, result) => {
            if !matches!(batch.listing, Listing::Loading(id) if id == request) {
                return jobs;
            }
            let Some(list) = result else {
                batch.listing = Listing::Failed;
                batch.selection = Selection::Failed;
                batch.timer(open, now, &mut jobs);
                return jobs;
            };
            batch.listing = Listing::Ready;
            batch.selection = list.selection;
            let pending = std::mem::take(&mut batch.pending);
            batch.accounts.retain(|id, _| {
                let keep = list.accounts.iter().any(|(key, _, _)| key == id);
                if !keep {
                    jobs.push(Job::Forget(id.clone()));
                }
                keep
            });
            batch.queue.retain(|id| batch.accounts.contains_key(id));
            for (id, signed_out, cached) in list.accounts {
                let active = Some(id.as_str()) == batch.selection.account();
                let card = batch.accounts.entry(id.clone()).or_insert_with(|| Card {
                    state: if cached.is_some() {
                        State::Ready
                    } else {
                        State::Empty
                    },
                    last: cached,
                    ..Card::default()
                });
                if signed_out {
                    card.state = State::SignedOut;
                    card.used = false;
                    batch.queue.retain(|key| key != &id);
                    continue;
                }
                if matches!(card.state, State::SignedOut) {
                    card.state = State::Empty;
                }
                card.used |= pending.contains(&id);
                let priority = active || card.used;
                if (open || priority) && card.due(active).is_some_and(|due| due <= now) {
                    batch.enqueue(&id, priority);
                }
            }
        }
        Event::Priority(id) => batch.enqueue(&id, true),
        Event::Used(id) => {
            // A reply can finish before the first inventory. Only confirmed Codex IDs may be read.
            if !batch.accounts.contains_key(&id) && !matches!(batch.listing, Listing::Ready) {
                batch.pending.insert(id);
                if matches!(batch.listing, Listing::Idle) {
                    return step(
                        batch,
                        Event::Discover(batch.session.clone(), None),
                        open,
                        now,
                    );
                }
                batch.timer(open, now, &mut jobs);
                return jobs;
            }
            // A short reply can finish during a read or its cooldown. Keep one pending
            // refresh for this credential even if the user closes the panel.
            if let Some(card) = batch.accounts.get_mut(&id)
                && !matches!(card.state, State::SignedOut)
            {
                card.used = true;
                if card.due(true).is_some_and(|due| due <= now) {
                    batch.enqueue(&id, true);
                }
            }
        }
        Event::Read(request, id, result) => {
            let Some(card) = batch.accounts.get_mut(&id) else {
                return jobs;
            };
            if !matches!(card.state, State::Reading(current) if current == request) {
                return jobs;
            }
            match result {
                Some(data) => {
                    jobs.push(Job::Store(data.clone()));
                    card.last = Some(data);
                    card.state = State::Ready;
                    card.failures = 0;
                }
                None => {
                    let delay = (COOLDOWN << card.failures.min(5)).min(BACKGROUND);
                    card.failures += 1;
                    card.state = State::Failed(now + delay);
                }
            }
        }
        Event::Timer(at) => {
            if batch.wake != Some(at) {
                return jobs;
            }
            batch.wake = None;
            return step(
                batch,
                Event::Discover(batch.session.clone(), None),
                open,
                now,
            );
        }
        Event::Close => {
            batch
                .queue
                .retain(|id| batch.accounts.get(id).is_some_and(|card| card.used));
            batch.wake = None;
        }
    }
    batch.fill(&mut jobs);
    batch.timer(open, now, &mut jobs);
    jobs
}

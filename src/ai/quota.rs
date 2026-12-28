use crate::ai::oauth::{
    extract_jwt_email, now_ms, persist_renewal, request_renewal, sign_in_part, with_renewal, Http,
    Persisted,
};
use crate::ai::reset_time::{deadline_after, now_unix, parse_rfc3339};
use crate::ai::store::{AccountSlot, AiAccountStore, AiProvider};
use crate::ai::watch::{self, FileWatch, Signal};
use crate::ai::winhttp;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::ErrorKind;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};
use windows::core::PCWSTR;
use windows::Win32::Security::Credentials::{CredFree, CredReadW, CREDENTIALW, CRED_TYPE_GENERIC};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuotaWindow {
    pub group: Option<String>,
    pub label: String,
    pub used: f32, // 0.0 .. 1.0
    /// Absolute reset instant in Unix seconds. `None` when the provider gave no usable time.
    #[serde(default)]
    pub resets_at: Option<i64>,
}

/// Why there is no reading. The view turns it into localized text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UsageFailure {
    Offline,
    Unavailable,
}

#[derive(Debug, Clone, Default)]
pub struct ProviderUsageState {
    pub plan: Option<String>,
    pub windows: Vec<QuotaWindow>,
    pub needs_sign_in: bool,
    pub failure: Option<UsageFailure>,
    pub loading: bool,
    pub stale: bool,
    /// Unix seconds when `windows` was received.
    pub observed_at: Option<i64>,
}

/// Two missed polls (120 s apart) plus slack.
const FRESH_SECS: i64 = 300;

impl ProviderUsageState {
    /// True when the reading may no longer match the account: the last fetch failed, it was loaded
    /// from the cache, it is old (e.g. right after sleep), or one of its windows has since reset.
    pub fn is_stale_at(&self, now: i64) -> bool {
        self.stale
            || self
                .observed_at
                .is_none_or(|t| !(-60..=FRESH_SECS).contains(&now.saturating_sub(t)))
            || self.windows.iter().any(|w| w.resets_at.is_some_and(|t| t <= now))
    }

    fn failed(failure: UsageFailure) -> Self {
        Self {
            failure: Some(failure),
            ..Default::default()
        }
    }

    fn signed_out() -> Self {
        Self {
            needs_sign_in: true,
            ..Default::default()
        }
    }
}

type SlotKey = (AiProvider, String);
type States = HashMap<SlotKey, ProviderUsageState>;

/// Salted digest naming the account behind a credential. It is the only trace of the account that
/// reaches the cache file, and it is comparable only within that file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct AccountId(String);

/// The credential document in use. Holds secrets, so it has no `Debug`.
struct Credentials {
    doc: Value,
    from_file: bool,
}

fn text<'a>(v: &'a Value, keys: &[&str]) -> Option<&'a str> {
    keys.iter()
        .find_map(|k| v.get(k).and_then(Value::as_str))
        .filter(|s| !s.is_empty())
}

fn jwt_subject(jwt: &str) -> Option<String> {
    let payload = URL_SAFE_NO_PAD.decode(jwt.split('.').nth(1)?).ok()?;
    let claims: Value = serde_json::from_slice(&payload).ok()?;
    text(&claims, &["sub"]).map(str::to_string)
}

fn account_id(salt: &[u8; 32], provider: AiProvider, doc: &Value) -> Option<AccountId> {
    let auth = sign_in_part(provider, doc)?;
    match provider {
        AiProvider::Codex => {
            let access = text(auth, &["access_token"])?;
            let user = jwt_subject(access)
                .or_else(|| text(auth, &["id_token"]).and_then(jwt_subject));
            let workspace = text(auth, &["account_id"]);
            // A workspace is shared by its members and a user can be in several: both count.
            if let (Some(user), Some(workspace)) = (&user, workspace) {
                return Some(digest(salt, provider, &["user", user, workspace]));
            }
            // One of them is missing, so the token stands in for it. What is known still counts:
            // the same token can be pointed at another workspace.
            let token = text(auth, &["refresh_token"]).unwrap_or(access);
            let user = user.as_deref().unwrap_or("");
            Some(match workspace {
                Some(workspace) => digest(salt, provider, &["token", token, user, "in", workspace]),
                None => digest(salt, provider, &["token", token, user, "no workspace"]),
            })
        }
        // Claude credentials name no account. An unchanged token proves the same account; one
        // replaced by someone else proves nothing, so it counts as a different account.
        AiProvider::Claude => {
            let token = text(auth, &["refreshToken", "refresh_token"])
                .or_else(|| text(auth, &["accessToken", "access_token"]))?;
            Some(digest(salt, provider, &["token", token]))
        }
    }
}

fn digest(salt: &[u8; 32], provider: AiProvider, parts: &[&str]) -> AccountId {
    let mut hash = Sha256::new();
    hash.update(salt);
    for part in std::iter::once(&provider.key()).chain(parts) {
        hash.update((part.len() as u64).to_le_bytes());
        hash.update(part.as_bytes());
    }
    AccountId(URL_SAFE_NO_PAD.encode(hash.finalize()))
}

#[derive(Serialize, Deserialize)]
struct CachedQuotaEntry {
    /// Required: entries written before readings were bound to an account do not load.
    account: AccountId,
    plan: Option<String>,
    windows: Vec<QuotaWindow>,
    observed_at: i64,
}

/// How a slot's last fetch ended, and for which account. `None` is a slot without credentials.
struct Outcome {
    account: Option<AccountId>,
    state: ProviderUsageState,
}

/// The last outcome of every slot. Nothing in it is shown until the credentials on disk are found
/// to belong to the account that produced it.
#[derive(Default)]
struct QuotaBook {
    salt: [u8; 32],
    outcomes: HashMap<SlotKey, Outcome>,
    dirty: bool,
}

impl QuotaBook {
    fn parse(raw: &str) -> Self {
        let mut map: HashMap<String, Value> = serde_json::from_str(raw).unwrap_or_default();
        let stored_salt = map
            .remove("salt")
            .and_then(|v| URL_SAFE_NO_PAD.decode(v.as_str()?).ok())
            .and_then(|b| <[u8; 32]>::try_from(b).ok());
        let mut salt = stored_salt.unwrap_or_default();
        if stored_salt.is_none() {
            let _ = getrandom::getrandom(&mut salt);
        }

        let total = map.len();
        let outcomes: HashMap<_, _> = map
            .into_iter()
            .filter_map(|(k, entry)| {
                let (prov, slot_id) = k.split_once(':')?;
                let prov = match prov {
                    "codex" => AiProvider::Codex,
                    "claude" => AiProvider::Claude,
                    _ => return None,
                };
                let entry: CachedQuotaEntry = serde_json::from_value(entry).ok()?;
                let outcome = Outcome {
                    account: Some(entry.account),
                    state: ProviderUsageState {
                        plan: entry.plan,
                        windows: entry.windows,
                        observed_at: Some(entry.observed_at),
                        stale: true,
                        ..Default::default()
                    },
                };
                (stored_salt.is_some() && !outcome.state.windows.is_empty())
                    .then(|| ((prov, slot_id.to_string()), outcome))
            })
            .collect();
        Self {
            salt,
            // Rewrite the file without whatever could not be tied to an account.
            dirty: outcomes.len() != total,
            outcomes,
        }
    }

    fn to_json(&self) -> Option<String> {
        let mut map = serde_json::Map::new();
        map.insert("salt".into(), json!(URL_SAFE_NO_PAD.encode(self.salt)));
        for ((prov, slot_id), Outcome { account, state }) in &self.outcomes {
            let (Some(account), Some(observed_at)) = (account, state.observed_at) else {
                continue;
            };
            let entry = CachedQuotaEntry {
                account: account.clone(),
                plan: state.plan.clone(),
                windows: state.windows.clone(),
                observed_at,
            };
            map.insert(cache_key(*prov, slot_id), serde_json::to_value(entry).ok()?);
        }
        serde_json::to_string_pretty(&map).ok()
    }

    fn forget(&mut self, key: &SlotKey) {
        if let Some(old) = self.outcomes.remove(key) {
            self.dirty |= !old.state.windows.is_empty();
        }
    }

    fn retain_slots(&mut self, provider: AiProvider, slots: &[AccountSlot]) {
        let gone: Vec<SlotKey> = self
            .outcomes
            .keys()
            .filter(|(p, id)| *p == provider && !slots.iter().any(|s| s.id == *id))
            .cloned()
            .collect();
        for key in gone {
            self.forget(&key);
        }
    }

    /// The slot's last outcome if `account` produced it. Any other one is erased.
    fn recall(
        &mut self,
        key: &SlotKey,
        account: &Option<AccountId>,
    ) -> Option<ProviderUsageState> {
        let last = self.outcomes.get(key)?;
        if last.account != *account {
            self.forget(key);
            return None;
        }
        Some(last.state.clone())
    }

    /// Stores what a fetch for `account` ended with and returns what to show for it. A failure
    /// keeps the same account's last reading, with its own deadlines.
    fn record(
        &mut self,
        key: &SlotKey,
        account: &Option<AccountId>,
        mut state: ProviderUsageState,
    ) -> ProviderUsageState {
        let last = self.recall(key, account).filter(|st| !st.windows.is_empty());
        match last {
            Some(last) if state.failure.is_some() => {
                state = ProviderUsageState {
                    failure: state.failure,
                    stale: true,
                    ..last
                };
            }
            last => self.dirty |= last.is_some() || !state.windows.is_empty(),
        }
        let outcome = Outcome {
            account: account.clone(),
            state: state.clone(),
        };
        self.outcomes.insert(key.clone(), outcome);
        state
    }
}

/// What a slot holds on disk right now.
struct Look {
    slots: Vec<AccountSlot>,
    slot: AccountSlot,
    creds: Option<Credentials>,
}

/// Local credentials and the provider requests made with them.
trait Accounts: Send + Sync {
    /// Where the active slot keeps its credentials.
    fn credential_file(&self, provider: AiProvider) -> PathBuf;

    /// Local reads only. Must not touch the network.
    fn look(&self, provider: AiProvider) -> Look;

    /// May block on the network. `None` when the credentials were replaced while renewing them.
    /// `renewing` gets the renewed document just before it is saved.
    fn fetch(
        &self,
        provider: AiProvider,
        slot: &AccountSlot,
        creds: &Credentials,
        renewing: &dyn Fn(&Value),
    ) -> Option<ProviderUsageState>;
}

struct LiveAccounts;

impl Accounts for LiveAccounts {
    fn credential_file(&self, provider: AiProvider) -> PathBuf {
        let slot = AiAccountStore::get_active_slot(provider);
        AiAccountStore::credential_file_path(provider, &slot)
    }

    fn look(&self, provider: AiProvider) -> Look {
        let slot = AiAccountStore::get_active_slot(provider);
        Look {
            slots: AiAccountStore::get_slots(provider),
            creds: read_credentials(provider, &slot),
            slot,
        }
    }

    fn fetch(
        &self,
        provider: AiProvider,
        slot: &AccountSlot,
        creds: &Credentials,
        renewing: &dyn Fn(&Value),
    ) -> Option<ProviderUsageState> {
        fetch_usage(provider, slot, creds, &winhttp::request, renewing)
    }
}

/// Everything both threads and the UI share, behind one lock that is never held during I/O.
#[derive(Default)]
struct Board {
    /// What the UI may show. A missing slot reads as loading.
    states: States,
    /// Goes up whenever the provider's readings are withdrawn. Whoever publishes must have read the
    /// credentials under the current generation, checked under the same lock as the write.
    generations: HashMap<AiProvider, u64>,
    /// Slot and account found by the last check.
    seen: HashMap<AiProvider, (String, Option<AccountId>)>,
    /// The latest renewal per slot: old and new name of one account.
    renewed: HashMap<SlotKey, (AccountId, AccountId)>,
    /// Providers that need a fetch, and the ones being fetched.
    wanted: HashSet<AiProvider>,
    busy: HashSet<AiProvider>,
    book: QuotaBook,
}

impl Board {
    fn generation(&self, provider: AiProvider) -> u64 {
        self.generations.get(&provider).copied().unwrap_or(0)
    }

    fn withdraw(&mut self, provider: AiProvider) {
        *self.generations.entry(provider).or_default() += 1;
        self.states.retain(|(p, _), _| *p != provider);
    }

    /// Whether `now` is the account `before` was, possibly under a token we renewed.
    fn same_account(
        &self,
        key: &SlotKey,
        before: &Option<AccountId>,
        now: &Option<AccountId>,
    ) -> bool {
        before == now
            || matches!(
                (self.renewed.get(key), before, now),
                (Some((from, to)), Some(before), Some(now)) if from == before && to == now
            )
    }

    /// Takes in a credential check made under the current generation. Withdraws everything if the
    /// slot or account is another one, then puts back what the account in place may see. Returns
    /// whether that changed anything on screen, and whether the account changed.
    fn observe(
        &mut self,
        provider: AiProvider,
        look: &Look,
        account: &Option<AccountId>,
    ) -> (bool, bool) {
        let key = (provider, look.slot.id.clone());
        self.book.retain_slots(provider, &look.slots);
        if let Some(last) = self.book.outcomes.get(&key) {
            if last.account != *account && self.same_account(&key, &last.account, account) {
                if let Some(last) = self.book.outcomes.get_mut(&key) {
                    last.account = account.clone();
                    self.book.dirty = true;
                }
            }
        }

        let moved = match self.seen.get(&provider) {
            Some((slot, last)) => *slot != key.1 || !self.same_account(&key, last, account),
            None => true,
        };
        self.seen.insert(provider, (key.1.clone(), account.clone()));
        if moved {
            self.withdraw(provider);
            self.wanted.insert(provider);
        }
        if self.states.contains_key(&key) {
            return (false, moved);
        }
        let fetching = self.wanted.contains(&provider) || self.busy.contains(&provider);
        let recalled = self.book.recall(&key, account);
        let state = ProviderUsageState {
            loading: fetching || recalled.is_none(),
            ..recalled.unwrap_or_default()
        };
        self.states.insert(key, state);
        (true, moved)
    }
}

/// How a poll ended, for scheduling the next one.
#[derive(Debug, PartialEq, Eq)]
enum PollEnd {
    Settled,
    Failed,
    /// The slot holds another account now. The result was thrown away and a new fetch is due.
    AccountChanged,
    /// The same account got new tokens from elsewhere while we renewed the old ones.
    Superseded,
}

struct Shared {
    board: Mutex<Board>,
    version: AtomicU64,
    /// Something on screen shows quotas.
    watching: AtomicBool,
    /// The UI asked for a check of both accounts.
    recheck: AtomicBool,
    stopped: AtomicBool,
    /// Wakes the checker to look at the three flags above.
    wake: Signal,
    cache: PathBuf,
    /// Held while writing the cache, so the two threads cannot save out of order.
    saving: Mutex<()>,
}

impl Shared {
    fn new(cache: PathBuf) -> Self {
        Self {
            board: Mutex::default(),
            version: AtomicU64::new(1),
            watching: AtomicBool::new(false),
            recheck: AtomicBool::new(true),
            stopped: AtomicBool::new(false),
            wake: Signal::new(),
            cache,
            saving: Mutex::new(()),
        }
    }

    fn board(&self) -> MutexGuard<'_, Board> {
        self.board.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn changed(&self) {
        self.version.fetch_add(1, Ordering::Relaxed);
    }

    fn load(&self) {
        let book = QuotaBook::parse(&fs::read_to_string(&self.cache).unwrap_or_default());
        self.board().book = book;
    }

    fn save(&self) {
        let _saving = self.saving.lock().unwrap_or_else(|e| e.into_inner());
        let json = {
            let mut board = self.board();
            let book = &mut board.book;
            // An all-zero salt means the system generator failed; keep those digests off the disk.
            if !std::mem::take(&mut book.dirty) || book.salt == [0; 32] {
                return;
            }
            book.to_json()
        };
        if let Some(parent) = self.cache.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Some(json) = json {
            let _ = fs::write(&self.cache, json);
        }
    }

    fn withdraw(&self, provider: AiProvider) {
        self.board().withdraw(provider);
        self.changed();
    }

    fn account(&self, provider: AiProvider, doc: &Value) -> Option<AccountId> {
        let salt = self.board().book.salt;
        account_id(&salt, provider, doc)
    }

    /// Reads the credentials and hands them to `then` under the lock. If the generation moved on
    /// during the read, what was read may be out of date, so it is read again.
    fn verify<R>(
        &self,
        accounts: &dyn Accounts,
        provider: AiProvider,
        then: impl FnOnce(&mut Board, &Look, &Option<AccountId>) -> R,
    ) -> (R, Look, Option<AccountId>) {
        loop {
            let generation = self.board().generation(provider);
            let look = accounts.look(provider);
            let account = look.creds.as_ref().and_then(|c| self.account(provider, &c.doc));
            let mut board = self.board();
            if board.generation(provider) == generation {
                let out = then(&mut board, &look, &account);
                drop(board);
                return (out, look, account);
            }
        }
    }

    /// Local check without a request. Returns whether the poller has something new to fetch.
    fn check(&self, accounts: &dyn Accounts, provider: AiProvider) -> bool {
        let ((shown, moved), ..) = self.verify(accounts, provider, |board, look, account| {
            board.observe(provider, look, account)
        });
        if shown {
            self.changed();
        }
        moved
    }

    /// Checks the account and marks its fetch as running. Returns what the fetch is for.
    fn begin(&self, accounts: &dyn Accounts, provider: AiProvider) -> (Look, Option<AccountId>) {
        let (_, look, used) = self.verify(accounts, provider, |board, look, account| {
            board.observe(provider, look, account);
            board.wanted.remove(&provider);
            board.busy.insert(provider);
            if let Some(state) = board.states.get_mut(&(provider, look.slot.id.clone())) {
                state.loading = true;
            }
        });
        self.changed();
        (look, used)
    }

    /// The fetch itself. Its result counts only if a check made after it, under the generation
    /// current by then, finds the same slot and account that the request was sent with.
    fn finish(
        &self,
        accounts: &dyn Accounts,
        provider: AiProvider,
        (look, used): (Look, Option<AccountId>),
    ) -> PollEnd {
        let key = (provider, look.slot.id.clone());
        let fetched = match &look.creds {
            None => Some(ProviderUsageState::signed_out()),
            Some(creds) => accounts.fetch(provider, &look.slot, creds, &|doc| {
                // Known before the file changes, so a check in between recognizes the account.
                let renewed = self.account(provider, doc);
                if let (Some(from), Some(to)) = (used.clone(), renewed) {
                    self.board().renewed.insert(key.clone(), (from, to));
                }
            }),
        };

        let (end, ..) = self.verify(accounts, provider, |board, look, account| {
            board.observe(provider, look, account);
            board.busy.remove(&provider);
            if look.slot.id != key.1 || !board.same_account(&key, &used, account) {
                return PollEnd::AccountChanged;
            }
            let Some(state) = fetched else {
                return PollEnd::Superseded;
            };
            let end = match state.failure {
                Some(_) => PollEnd::Failed,
                None => PollEnd::Settled,
            };
            let mut state = board.book.record(&key, account, state);
            state.loading = board.wanted.contains(&provider);
            board.states.insert(key.clone(), state);
            end
        });
        self.changed();
        end
    }
}

/// Compares the accounts on disk with the ones on screen when the UI asks or, while quotas are on
/// screen, when Windows reports a change to a credential file. Never waits for a request, so an
/// account switched in a CLI is noticed even while the network hangs. Never looks on a timer.
fn run_checker(shared: &Shared, accounts: &dyn Accounts, poller: Sender<()>) {
    let mut watches: HashMap<AiProvider, FileWatch> = HashMap::new();
    loop {
        if shared.stopped.load(Ordering::SeqCst) {
            return;
        }
        let asked = shared.recheck.swap(false, Ordering::SeqCst);
        let watching = shared.watching.load(Ordering::SeqCst);
        if !watching {
            watches.clear();
        }
        let mut checked = false;
        for provider in AiProvider::ALL {
            let changed = watches.get_mut(&provider).is_some_and(FileWatch::changed);
            if asked && watching {
                // Before the check, so a change right after it is not missed.
                let file = accounts.credential_file(provider);
                if !watches.get(&provider).is_some_and(|w| w.is_live() && w.covers(&file)) {
                    watches.remove(&provider);
                    watches.extend(FileWatch::new(&file).map(|w| (provider, w)));
                }
            }
            if asked || changed {
                checked = true;
                if shared.check(accounts, provider) {
                    let _ = poller.send(());
                }
            }
        }
        if checked {
            shared.save();
        }
        // A folder that went away is looked for again only when the UI asks, so this cannot spin.
        watches.retain(|_, w| w.is_live());
        if !watch::wait(&shared.wake, watches.values()) {
            if watches.is_empty() {
                return;
            }
            watches.clear();
        }
    }
}

fn run_poller(shared: &Shared, accounts: &dyn Accounts, wake: Receiver<()>) {
    // Fast retry backoff when offline right after PC boot (4s -> 10s -> 20s -> 45s -> 120s)
    const RETRY_SECS: [u64; 5] = [4, 10, 20, 45, 120];
    let mut fail_streak: HashMap<AiProvider, usize> = HashMap::new();
    let mut next_due: HashMap<AiProvider, Instant> = HashMap::new();
    loop {
        for provider in AiProvider::ALL {
            let due = next_due.get(&provider).is_none_or(|&t| Instant::now() >= t);
            if !due && !shared.board().wanted.contains(&provider) {
                continue;
            }
            let begun = shared.begin(accounts, provider);
            // The request may hang; an erased reading should not stay on the disk that long.
            shared.save();
            let delay = match shared.finish(accounts, provider, begun) {
                PollEnd::Settled => {
                    fail_streak.insert(provider, 0);
                    120
                }
                PollEnd::Failed => {
                    let s = fail_streak.entry(provider).or_insert(0);
                    let delay = RETRY_SECS[(*s).min(RETRY_SECS.len() - 1)];
                    *s = (*s + 1).min(RETRY_SECS.len() - 1);
                    delay
                }
                // Already wanted, so the next round takes it whatever is set here.
                PollEnd::AccountChanged => 120,
                PollEnd::Superseded => RETRY_SECS[0],
            };
            next_due.insert(provider, Instant::now() + Duration::from_secs(delay));
            shared.save();
        }
        if !shared.board().wanted.is_empty() {
            continue;
        }
        let now = Instant::now();
        let wait = next_due.values().map(|t| t.saturating_duration_since(now)).min();
        // Waits do not count time asleep, so look at the clock now and then to notice a resume.
        let wait = wait.unwrap_or_default().min(Duration::from_secs(2));
        if wake.recv_timeout(wait) == Err(RecvTimeoutError::Disconnected) {
            return;
        }
        while wake.try_recv().is_ok() {}
    }
}

fn quota_cache_path() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("ChalzDock").join("quota_cache.json")
}

fn cache_key(prov: AiProvider, slot_id: &str) -> String {
    let p = match prov {
        AiProvider::Codex => "codex",
        AiProvider::Claude => "claude",
    };
    format!("{p}:{slot_id}")
}

pub struct AiQuotaManager {
    shared: Arc<Shared>,
    poller: Sender<()>,
}

impl Drop for AiQuotaManager {
    fn drop(&mut self) {
        self.shared.stopped.store(true, Ordering::SeqCst);
        self.shared.wake.set();
    }
}

impl AiQuotaManager {
    pub fn start() -> Self {
        Self::start_with(Arc::new(LiveAccounts), quota_cache_path())
    }

    fn start_with(accounts: Arc<dyn Accounts + 'static>, cache: PathBuf) -> Self {
        let shared = Arc::new(Shared::new(cache));
        let (poller, poller_rx) = channel();
        let (bg, to_poller) = (Arc::clone(&shared), poller.clone());
        thread::spawn(move || {
            bg.load();
            let (shared, live) = (Arc::clone(&bg), Arc::clone(&accounts));
            thread::spawn(move || run_poller(&shared, &*live, poller_rx));
            run_checker(&bg, &*accounts, to_poller);
        });
        Self {
            shared,
            poller,
        }
    }

    pub fn version(&self) -> u64 {
        self.shared.version.load(Ordering::Relaxed)
    }

    pub fn request_refresh(&self, provider: AiProvider) {
        self.shared.board().wanted.insert(provider);
        let _ = self.poller.send(());
    }

    /// Call before drawing whenever the places that show quotas change. `opened` hides every reading
    /// until a local check, which makes no request, finds its account still signed in. `watching`
    /// says whether any place shows quotas; the credential files are watched only then.
    pub fn surfaces_changed(&self, opened: bool, watching: bool) {
        self.shared.watching.store(watching, Ordering::SeqCst);
        if opened {
            for provider in AiProvider::ALL {
                self.shared.withdraw(provider);
            }
            self.shared.recheck.store(true, Ordering::SeqCst);
        }
        self.shared.wake.set();
    }

    /// Withdraws the provider's readings at once, then checks the account and fetches again.
    pub fn account_changed(&self, provider: AiProvider) {
        self.shared.withdraw(provider);
        self.shared.recheck.store(true, Ordering::SeqCst);
        self.shared.wake.set();
        self.request_refresh(provider);
    }

    pub fn get_state(&self, provider: AiProvider, slot_id: &str) -> ProviderUsageState {
        self.shared
            .board()
            .states
            .get(&(provider, slot_id.to_string()))
            .cloned()
            .unwrap_or_else(|| ProviderUsageState {
                loading: true,
                ..Default::default()
            })
    }
}

fn read_credentials(provider: AiProvider, slot: &AccountSlot) -> Option<Credentials> {
    let path = AiAccountStore::credential_file_path(provider, slot);
    for attempt in 0..4 {
        // A CLI, or our own renewal, may be halfway through writing the file.
        if attempt > 0 {
            thread::sleep(Duration::from_millis(40));
        }
        let (raw, from_file) = match fs::read_to_string(&path) {
            Ok(raw) => (raw, true),
            Err(e) if e.kind() == ErrorKind::NotFound => {
                if provider != AiProvider::Claude || !slot.is_default {
                    return None;
                }
                (read_keyring("Claude Code-credentials")?, false)
            }
            Err(_) => continue,
        };
        if let Ok(doc) = serde_json::from_str(&raw) {
            return Some(Credentials { doc, from_file });
        }
    }
    None
}

fn fetch_usage(
    provider: AiProvider,
    slot: &AccountSlot,
    creds: &Credentials,
    http: &Http,
    renewing: &dyn Fn(&Value),
) -> Option<ProviderUsageState> {
    let path = AiAccountStore::credential_file_path(provider, slot);
    // The new access token, unless the file was given other credentials during the request.
    let renew = |refresh: &str| -> Option<Renewal> {
        let tokens = request_renewal(http, provider, refresh)?;
        if creds.from_file {
            if let Some(doc) = with_renewal(provider, &creds.doc, &tokens) {
                renewing(&doc);
            }
            if persist_renewal(provider, &path, &creds.doc, &tokens) == Persisted::Superseded {
                return Some(Renewal::Superseded);
            }
        }
        Some(Renewal::Access(tokens.access))
    };
    match provider {
        AiProvider::Codex => fetch_codex(slot, creds, http, &renew),
        AiProvider::Claude => fetch_claude(creds, http, &renew),
    }
}

enum Renewal {
    Access(String),
    Superseded,
}

type Renew<'a> = dyn Fn(&str) -> Option<Renewal> + 'a;

fn fetch_codex(
    slot: &AccountSlot,
    creds: &Credentials,
    http: &Http,
    renew: &Renew,
) -> Option<ProviderUsageState> {
    let Some(tokens) = creds.doc.get("tokens") else {
        return Some(ProviderUsageState::signed_out());
    };
    let Some(mut access) = text(tokens, &["access_token"]).map(str::to_string) else {
        return Some(ProviderUsageState::signed_out());
    };
    let refresh_tok = tokens.get("refresh_token").and_then(|x| x.as_str());
    if let Some(em) = tokens
        .get("id_token")
        .and_then(|x| x.as_str())
        .and_then(extract_jwt_email)
        .or_else(|| extract_jwt_email(&access))
    {
        AiAccountStore::update_slot_label_from_email(AiProvider::Codex, &slot.id, &em);
    }

    let acct_id = tokens.get("account_id").and_then(|x| x.as_str());

    for attempt in 0..2 {
        let bearer = format!("Bearer {access}");
        let mut headers = vec![("Authorization", bearer.as_str())];
        if let Some(aid) = acct_id {
            headers.push(("ChatGPT-Account-Id", aid));
        }

        let Ok(resp) = http(
            "GET",
            "https://chatgpt.com/backend-api/wham/usage",
            &headers,
            None,
        ) else {
            return Some(ProviderUsageState::failed(UsageFailure::Offline));
        };
        if resp.status == 401 {
            if attempt == 0 {
                match refresh_tok.and_then(renew) {
                    Some(Renewal::Access(new_access)) => {
                        access = new_access;
                        continue;
                    }
                    Some(Renewal::Superseded) => return None,
                    None => {}
                }
            }
            return Some(ProviderUsageState::signed_out());
        }
        if resp.status >= 200 && resp.status < 300 {
            let observed_at = now_unix();
            if let Some((plan, windows)) = parse_codex_quota(&resp.body, observed_at) {
                return Some(ProviderUsageState {
                    plan,
                    windows,
                    observed_at: Some(observed_at),
                    ..Default::default()
                });
            }
        }
        break;
    }
    Some(ProviderUsageState::failed(UsageFailure::Unavailable))
}

fn fetch_claude(creds: &Credentials, http: &Http, renew: &Renew) -> Option<ProviderUsageState> {
    let auth = sign_in_part(AiProvider::Claude, &creds.doc)?;
    let mut token = text(auth, &["accessToken", "access_token"])
        .unwrap_or_default()
        .to_string();
    let refresh = text(auth, &["refreshToken", "refresh_token"]);
    let plan = text(auth, &["subscriptionType"]).map(str::to_string);
    let expired = auth
        .get("expiresAt")
        .and_then(|x| x.as_i64())
        .map(|ms| ms <= now_ms() + 60_000)
        .unwrap_or(false);

    if token.is_empty() || expired {
        match refresh.and_then(renew) {
            Some(Renewal::Access(new_access)) => token = new_access,
            Some(Renewal::Superseded) => return None,
            None => {}
        }
    }
    if token.is_empty() {
        return Some(ProviderUsageState::signed_out());
    }
    Some(request_claude_usage(&token, plan, http))
}

fn request_claude_usage(token: &str, plan: Option<String>, http: &Http) -> ProviderUsageState {
    let bearer = format!("Bearer {token}");
    let Ok(resp) = http(
        "GET",
        "https://api.anthropic.com/api/oauth/usage",
        &[
            ("Authorization", &bearer),
            ("anthropic-beta", "oauth-2025-04-20"),
        ],
        None,
    ) else {
        return ProviderUsageState::failed(UsageFailure::Offline);
    };
    if resp.status == 401 {
        return ProviderUsageState::signed_out();
    }
    if resp.status >= 200 && resp.status < 300 {
        if let Some(windows) = parse_claude_quota(&resp.body) {
            return ProviderUsageState {
                plan,
                windows,
                observed_at: Some(now_unix()),
                ..Default::default()
            };
        }
    }
    ProviderUsageState::failed(UsageFailure::Unavailable)
}

fn codex_window_label(win: &Value, default_label: &str) -> String {
    let secs = win
        .get("limit_window_seconds")
        .and_then(|x| {
            x.as_u64()
                .or_else(|| x.as_f64().filter(|f| *f > 0.0 && f.is_finite()).map(|f| f.round() as u64))
        })
        .filter(|&s| s > 0);
    let Some(secs) = secs else {
        return default_label.to_string();
    };
    const DAY: u64 = 86_400;
    const HOUR: u64 = 3_600;
    if secs == 7 * DAY {
        "Weekly".to_string()
    } else if secs >= DAY && secs.is_multiple_of(DAY) {
        format!("{}d", secs / DAY)
    } else if secs >= HOUR {
        format!("{}h", secs / HOUR)
    } else {
        format!("{}m", (secs / 60).max(1))
    }
}

/// `observed_at` is when the response arrived; its relative reset times are anchored there once.
pub fn parse_codex_quota(
    json: &str,
    observed_at: i64,
) -> Option<(Option<String>, Vec<QuotaWindow>)> {
    let v: Value = serde_json::from_str(json).ok()?;
    let plan = v
        .get("plan_type")
        .and_then(|x| x.as_str())
        .map(str::to_string);
    let limits = v.get("rate_limit")?;
    let mut out = Vec::new();
    for (key, default_lbl) in [
        ("primary_window", "Session (5 h)"),
        ("secondary_window", "Weekly"),
    ] {
        let Some(w) = limits.get(key) else { continue };
        let Some(pct) = w.get("used_percent").and_then(|x| x.as_f64()) else {
            continue;
        };
        let resets_at = w
            .get("reset_after_seconds")
            .and_then(|x| x.as_f64())
            .and_then(|secs| deadline_after(observed_at, secs));
        out.push(QuotaWindow {
            group: None,
            label: codex_window_label(w, default_lbl),
            used: (pct / 100.0).clamp(0.0, 1.0) as f32,
            resets_at,
        });
    }
    if out.is_empty() {
        None
    } else {
        Some((plan, out))
    }
}

pub fn parse_claude_quota(json: &str) -> Option<Vec<QuotaWindow>> {
    let v: Value = serde_json::from_str(json).ok()?;
    let mut out = Vec::new();
    for (key, label) in [("five_hour", "Session (5 h)"), ("seven_day", "Weekly")] {
        let Some(w) = v.get(key) else { continue };
        let Some(pct) = w.get("utilization").and_then(|x| x.as_f64()) else {
            continue;
        };
        let resets_at = w
            .get("resets_at")
            .and_then(|x| x.as_str())
            .and_then(parse_rfc3339);
        out.push(QuotaWindow {
            group: None,
            label: label.to_string(),
            used: (pct / 100.0).clamp(0.0, 1.0) as f32,
            resets_at,
        });
    }
    if out.is_empty() { None } else { Some(out) }
}

fn read_keyring(target: &str) -> Option<String> {
    let wide: Vec<u16> = target.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        let mut ptr: *mut CREDENTIALW = std::ptr::null_mut();
        if CredReadW(PCWSTR(wide.as_ptr()), CRED_TYPE_GENERIC, 0, &mut ptr).is_err()
            || ptr.is_null()
        {
            return None;
        }
        let cred = &*ptr;
        let out = if !cred.CredentialBlob.is_null() && cred.CredentialBlobSize > 0 {
            let slice =
                std::slice::from_raw_parts(cred.CredentialBlob, cred.CredentialBlobSize as usize);
            String::from_utf8(slice.to_vec()).ok()
        } else {
            None
        };
        CredFree(ptr as *const _);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::ManuallyDrop;

    // 2026-12-28T12:00:00Z
    const NOW: i64 = 1_798_459_200;

    #[test]
    fn parses_codex_and_claude_payloads() {
        let cdx = r#"{"plan_type":"plus","rate_limit":{"primary_window":{"used_percent":12,"reset_after_seconds":3600},"secondary_window":{"used_percent":45}}}"#;
        let (plan, cw) = parse_codex_quota(cdx, NOW).unwrap();
        assert_eq!(plan.as_deref(), Some("plus"));
        assert_eq!(cw.len(), 2);
        assert!((cw[0].used - 0.12).abs() < 1e-4);

        let cld = r#"{"five_hour":{"utilization":25},"seven_day":{"utilization":60}}"#;
        let lw = parse_claude_quota(cld).unwrap();
        assert_eq!(lw.len(), 2);
        assert!((lw[1].used - 0.60).abs() < 1e-4);
    }

    #[test]
    fn codex_quota_derives_window_labels_from_limit_window_seconds() {
        // Weekly-only primary window (604800s = 7d) must label as "Weekly", NOT "5h"
        let weekly_primary = r#"{"plan_type":"free","rate_limit":{"primary_window":{"used_percent":30,"limit_window_seconds":604800,"reset_after_seconds":86400}}}"#;
        let (_, wins) = parse_codex_quota(weekly_primary, NOW).unwrap();
        assert_eq!(wins.len(), 1);
        assert_eq!(wins[0].label, "Weekly");
        assert!(!wins[0].label.contains("5h"));

        // 5-hour primary (18000s) + 7-day secondary (604800s)
        let dual = r#"{"plan_type":"plus","rate_limit":{"primary_window":{"used_percent":15,"limit_window_seconds":18000},"secondary_window":{"used_percent":40,"limit_window_seconds":604800}}}"#;
        let (_, wins) = parse_codex_quota(dual, NOW).unwrap();
        assert_eq!(wins.len(), 2);
        assert_eq!(wins[0].label, "5h");
        assert_eq!(wins[1].label, "Weekly");

        // 14-day, 15-hour, 1-day, and 15-minute custom windows must keep exact durations
        let custom = r#"{"rate_limit":{"primary_window":{"used_percent":10,"limit_window_seconds":1209600},"secondary_window":{"used_percent":20,"limit_window_seconds":54000}}}"#;
        let (_, wins) = parse_codex_quota(custom, NOW).unwrap();
        assert_eq!(wins[0].label, "14d");
        assert_eq!(wins[1].label, "15h");

        let custom2 = r#"{"rate_limit":{"primary_window":{"used_percent":10,"limit_window_seconds":86400},"secondary_window":{"used_percent":20,"limit_window_seconds":900}}}"#;
        let (_, wins2) = parse_codex_quota(custom2, NOW).unwrap();
        assert_eq!(wins2[0].label, "1d");
        assert_eq!(wins2[1].label, "15m");
    }

    #[test]
    fn claude_deadlines_keep_their_offset_for_both_windows() {
        let wins = parse_claude_quota(
            r#"{"five_hour":{"utilization":12,"resets_at":"2026-12-28T23:00:00.123+08:00"},
                "seven_day":{"utilization":40,"resets_at":"2026-12-31T09:00:00-05:00"}}"#,
        )
        .unwrap();
        assert_eq!(wins[0].resets_at, Some(NOW + 3 * 3600));
        assert_eq!(wins[1].resets_at, Some(NOW + 3 * 86_400 + 2 * 3600));
    }

    #[test]
    fn missing_or_malformed_deadlines_stay_unknown_without_losing_the_percentage() {
        let wins = parse_claude_quota(
            r#"{"five_hour":{"utilization":0,"resets_at":null},
                "seven_day":{"utilization":15,"resets_at":"2026-12-31 09:00"}}"#,
        )
        .unwrap();
        assert_eq!(wins.len(), 2);
        assert!(wins.iter().all(|w| w.resets_at.is_none()));

        let (_, wins) = parse_codex_quota(
            r#"{"rate_limit":{"primary_window":{"used_percent":5,"reset_after_seconds":-9},
                "secondary_window":{"used_percent":6,"reset_after_seconds":"soon"}}}"#,
            NOW,
        )
        .unwrap();
        assert_eq!(wins.len(), 2);
        assert!(wins.iter().all(|w| w.resets_at.is_none()));
    }

    fn codex_reading() -> ProviderUsageState {
        let (plan, windows) = parse_codex_quota(
            r#"{"plan_type":"plus","rate_limit":{
                "primary_window":{"used_percent":12,"limit_window_seconds":18000,"reset_after_seconds":3600},
                "secondary_window":{"used_percent":45,"limit_window_seconds":604800,"reset_after_seconds":90000}}}"#,
            NOW,
        )
        .unwrap();
        ProviderUsageState { plan, windows, observed_at: Some(NOW), ..Default::default() }
    }

    fn jwt(sub: &str) -> String {
        let claims = json!({ "sub": sub }).to_string();
        format!("h.{}.s", URL_SAFE_NO_PAD.encode(claims))
    }

    fn codex_doc(user: &str, workspace: &str, token: &str) -> Value {
        json!({"tokens": {"access_token": jwt(user), "refresh_token": token, "account_id": workspace}})
    }

    fn claude_doc(token: &str) -> Value {
        json!({"claudeAiOauth": {"accessToken": format!("access-{token}"), "refreshToken": token}})
    }

    /// Two accounts per provider, as they would appear one after the other in the same slot.
    fn accounts() -> [(AiProvider, Value, Value); 2] {
        [
            (AiProvider::Codex, codex_doc("user-a", "ws-a", "ra"), codex_doc("user-b", "ws-b", "rb")),
            (AiProvider::Claude, claude_doc("ra"), claude_doc("rb")),
        ]
    }

    fn offline() -> ProviderUsageState {
        ProviderUsageState::failed(UsageFailure::Offline)
    }

    fn assert_nothing_from_a(st: &ProviderUsageState) {
        assert!(st.windows.is_empty() && st.plan.is_none() && st.observed_at.is_none());
    }

    fn slot(id: &str) -> AccountSlot {
        AccountSlot { id: id.into(), label: id.into(), cred_dir: None, is_default: false }
    }

    type Fetch = dyn Fn(&Fake, &dyn Fn(&Value)) -> Option<ProviderUsageState> + Send + Sync;

    /// Credentials held in memory and a scripted provider. The other provider is signed out.
    struct Fake {
        provider: AiProvider,
        /// Active slot, then every slot with its credential document.
        disk: Mutex<(String, HashMap<String, Value>)>,
        fetch: Mutex<Arc<Fetch>>,
        fetches: AtomicU64,
        /// Credential reads, of either provider.
        looks: AtomicU64,
        /// Keeps the default slot's credentials in a real file instead.
        temp: Option<TempSlot>,
        on_look: Mutex<Option<Box<dyn FnMut() + Send>>>,
    }

    impl Fake {
        fn new(provider: AiProvider) -> Self {
            Self {
                provider,
                disk: Mutex::new(("default".into(), HashMap::from([("default".into(), json!({}))]))),
                fetch: Mutex::new(Arc::new(|_, _| Some(offline()))),
                fetches: AtomicU64::new(0),
                looks: AtomicU64::new(0),
                temp: None,
                on_look: Mutex::new(None),
            }
        }

        fn sign_in(&self, doc: &Value) {
            if let Some(temp) = &self.temp {
                // The way a CLI does it: a new file moved over the old one.
                let path = temp.path(self.provider);
                fs::write(path.with_extension("new"), doc.to_string()).unwrap();
                fs::rename(path.with_extension("new"), path).unwrap();
            }
            let mut disk = self.disk.lock().unwrap();
            let active = disk.0.clone();
            disk.1.insert(active, doc.clone());
        }

        fn select(&self, id: &str) {
            let mut disk = self.disk.lock().unwrap();
            disk.0 = id.into();
            disk.1.entry(id.into()).or_insert_with(|| json!({}));
        }

        fn remove(&self, id: &str) {
            let mut disk = self.disk.lock().unwrap();
            disk.1.remove(id);
            disk.0 = "default".into();
        }

        fn answer(
            &self,
            f: impl Fn(&Fake, &dyn Fn(&Value)) -> Option<ProviderUsageState> + Send + Sync + 'static,
        ) {
            *self.fetch.lock().unwrap() = Arc::new(f);
        }

        fn fetches(&self) -> u64 {
            self.fetches.load(Ordering::SeqCst)
        }

        fn looks(&self) -> u64 {
            self.looks.load(Ordering::SeqCst)
        }
    }

    impl Accounts for Fake {
        fn credential_file(&self, provider: AiProvider) -> PathBuf {
            match &self.temp {
                Some(temp) if provider == self.provider => temp.path(provider),
                _ => PathBuf::new(),
            }
        }

        fn look(&self, provider: AiProvider) -> Look {
            self.looks.fetch_add(1, Ordering::SeqCst);
            if provider != self.provider {
                return Look { slots: vec![slot("default")], slot: slot("default"), creds: None };
            }
            let look = {
                let disk = self.disk.lock().unwrap();
                let creds = match &self.temp {
                    Some(temp) => read_credentials(provider, &temp.0),
                    None => Some(Credentials { doc: disk.1[&disk.0].clone(), from_file: true }),
                };
                Look {
                    slots: disk.1.keys().map(|id| slot(id)).collect(),
                    slot: slot(&disk.0),
                    creds,
                }
            };
            // Whatever happens here happens after the read and before its result is used.
            if let Some(f) = self.on_look.lock().unwrap().as_mut() {
                f();
            }
            look
        }

        fn fetch(
            &self,
            _: AiProvider,
            _: &AccountSlot,
            _: &Credentials,
            renewing: &dyn Fn(&Value),
        ) -> Option<ProviderUsageState> {
            self.fetches.fetch_add(1, Ordering::SeqCst);
            let f = Arc::clone(&self.fetch.lock().unwrap());
            f(self, renewing)
        }
    }

    fn poll(shared: &Shared, accounts: &dyn Accounts, provider: AiProvider) -> PollEnd {
        let begun = shared.begin(accounts, provider);
        shared.finish(accounts, provider, begun)
    }

    /// The real check and poll without their threads.
    struct Bench {
        shared: Arc<Shared>,
        fake: Fake,
    }

    impl Bench {
        fn new(provider: AiProvider, cache: &str) -> Self {
            let shared = Arc::new(Shared::new(PathBuf::from("unused")));
            shared.board().book = QuotaBook::parse(cache);
            Self { shared, fake: Fake::new(provider) }
        }

        fn poll(&self, doc: &Value, result: ProviderUsageState) -> PollEnd {
            self.poll_during(doc, doc, result)
        }

        /// `after` is what the slot holds once the request returns.
        fn poll_during(&self, before: &Value, after: &Value, result: ProviderUsageState) -> PollEnd {
            let after = after.clone();
            self.poll_with(before, move |fake, _| {
                fake.sign_in(&after);
                Some(result.clone())
            })
        }

        fn poll_with(
            &self,
            before: &Value,
            f: impl Fn(&Fake, &dyn Fn(&Value)) -> Option<ProviderUsageState> + Send + Sync + 'static,
        ) -> PollEnd {
            self.fake.sign_in(before);
            self.fake.answer(f);
            poll(&self.shared, &self.fake, self.fake.provider)
        }

        fn check(&self) -> bool {
            self.shared.check(&self.fake, self.fake.provider)
        }

        fn shown(&self) -> ProviderUsageState {
            let id = self.fake.disk.lock().unwrap().0.clone();
            self.shared
                .board()
                .states
                .get(&(self.fake.provider, id))
                .cloned()
                .unwrap_or_else(|| ProviderUsageState { loading: true, ..Default::default() })
        }

        fn restart(&self) -> Self {
            Self::new(self.fake.provider, &self.shared.board().book.to_json().unwrap())
        }

        fn saved(&self) -> Value {
            serde_json::from_str(&self.shared.board().book.to_json().unwrap()).unwrap()
        }

        /// Readings that would be written to the cache file.
        fn saved_readings(&self) -> usize {
            self.saved().as_object().unwrap().len() - 1
        }
    }

    #[test]
    fn same_account_keeps_its_reading_and_deadlines_offline_and_after_restart() {
        for (provider, a, _) in accounts() {
            let bench = Bench::new(provider, "");
            assert_eq!(bench.poll(&a, codex_reading()), PollEnd::Settled);
            assert!(!bench.shown().stale && !bench.shown().loading);

            assert_eq!(bench.poll(&a, offline()), PollEnd::Failed);
            let st = bench.shown();
            assert!(st.stale && st.failure == Some(UsageFailure::Offline));

            // Restarted without a network, and still the same account.
            let bench = bench.restart();
            assert!(!bench.shared.board().book.dirty);
            assert_eq!(bench.poll(&a, offline()), PollEnd::Failed);
            let st = bench.shown();
            assert_eq!(st.plan.as_deref(), Some("plus"));
            assert_eq!(st.windows[0].resets_at, Some(NOW + 3600));
            assert_eq!(st.windows[1].resets_at, Some(NOW + 90_000));
            assert_eq!(st.observed_at, Some(NOW));
            assert!(st.stale);
        }
    }

    #[test]
    fn another_account_in_the_same_slot_never_sees_the_previous_reading() {
        for (provider, a, b) in accounts() {
            for restarted in [false, true] {
                let mut bench = Bench::new(provider, "");
                bench.poll(&a, codex_reading());
                if restarted {
                    bench = bench.restart();
                }
                // While loading, before any response.
                bench.fake.sign_in(&b);
                assert!(bench.check(), "a new account is fetched");
                assert_nothing_from_a(&bench.shown());
                assert!(bench.shown().loading);

                assert_eq!(bench.poll(&b, offline()), PollEnd::Failed);
                assert_nothing_from_a(&bench.shown());

                // Erased for good: going back to A offline finds nothing, in memory or on disk.
                assert!(bench.shared.board().book.dirty);
                let bench = bench.restart();
                bench.poll(&a, offline());
                assert_nothing_from_a(&bench.shown());
            }
        }
    }

    #[test]
    fn a_result_that_arrives_after_the_account_changed_is_discarded() {
        for (provider, a, b) in accounts() {
            for result in [codex_reading(), offline(), ProviderUsageState::signed_out()] {
                // Noticed by the poll itself, or first by a check while the request hangs.
                for checked in [false, true] {
                    let bench = Bench::new(provider, "");
                    bench.poll(&a, codex_reading());
                    let (shared, b2, result) = (Arc::clone(&bench.shared), b.clone(), result.clone());
                    let end = bench.poll_with(&a, move |fake, _| {
                        fake.sign_in(&b2);
                        if checked {
                            assert!(shared.check(fake, fake.provider));
                        }
                        Some(result.clone())
                    });
                    assert_eq!(end, PollEnd::AccountChanged);
                    assert_nothing_from_a(&bench.shown());
                    assert!(bench.shown().loading && !bench.shown().needs_sign_in);
                    assert_eq!(bench.saved_readings(), 0);
                    assert!(bench.shared.board().wanted.contains(&provider));
                }
            }
        }
    }

    #[test]
    fn signing_out_erases_the_reading() {
        for (provider, a, _) in accounts() {
            let empty = json!({});
            // Signed out in the CLI, and signed out while a request was running.
            for before in [&empty, &a] {
                let bench = Bench::new(provider, "");
                bench.poll(&a, codex_reading());
                let result = if before == &a { codex_reading() } else { ProviderUsageState::signed_out() };
                bench.poll_during(before, &empty, result);
                assert_nothing_from_a(&bench.shown());
                assert_eq!(bench.saved_readings(), 0);
                assert!(bench.shared.board().book.dirty);
            }
            // The server rejected the session. The prompt survives reopening the page.
            let bench = Bench::new(provider, "");
            bench.poll(&a, codex_reading());
            bench.poll(&a, ProviderUsageState::signed_out());
            assert!(bench.shown().needs_sign_in);
            assert_eq!(bench.saved_readings(), 0);
            bench.shared.withdraw(provider);
            assert!(!bench.check());
            assert!(bench.shown().needs_sign_in && !bench.shown().loading);
        }
    }

    #[test]
    fn a_withdrawn_reading_returns_only_through_a_check_made_afterwards() {
        for (provider, a, b) in accounts() {
            let bench = Bench::new(provider, "");
            bench.poll(&a, codex_reading());

            // Several withdrawals in a row, each landing between a check's read and its use. None
            // of those reads may publish, and the check does not end before one that counts.
            bench.shared.withdraw(provider);
            let (shared, mut left) = (Arc::clone(&bench.shared), 5);
            let before = bench.fake.looks();
            *bench.fake.on_look.lock().unwrap() = Some(Box::new(move || {
                assert!(shared.board().states.is_empty());
                if left > 0 {
                    left -= 1;
                    shared.withdraw(provider);
                }
            }));
            assert!(!bench.check());
            assert_eq!(bench.fake.looks() - before, 6);
            *bench.fake.on_look.lock().unwrap() = None;

            // Same account: back without a request, and not marked as cached or loading.
            let st = bench.shown();
            assert!(st.windows.len() == 2 && !st.stale && !st.loading);
            assert_eq!(bench.fake.fetches(), 1);
            let version = bench.shared.version.load(Ordering::Relaxed);
            assert!(!bench.check());
            assert_eq!(bench.shared.version.load(Ordering::Relaxed), version, "idle checks redraw nothing");

            // Another account that signed in between the read and the withdrawal.
            bench.shared.withdraw(provider);
            bench.fake.sign_in(&b);
            assert!(bench.check());
            assert_nothing_from_a(&bench.shown());
        }
    }

    #[test]
    fn a_change_is_not_lost_when_the_poller_moves_on_during_its_check() {
        // The file changes twice. The poller takes in the first change while the checker, holding
        // the only notice of the second, is still reading.
        let (provider, a, b) = accounts()[0].clone();
        let c = codex_doc("user-c", "ws-c", "rc");
        let bench = Bench::new(provider, "");
        bench.poll(&a, codex_reading());
        bench.fake.sign_in(&c);
        let (shared, mut first) = (Arc::clone(&bench.shared), true);
        *bench.fake.on_look.lock().unwrap() = Some(Box::new(move || {
            if std::mem::take(&mut first) {
                let look = Look { slots: vec![slot("default")], slot: slot("default"), creds: None };
                let salt = shared.board().book.salt;
                shared.board().observe(provider, &look, &account_id(&salt, provider, &b));
            }
        }));
        assert!(bench.check());
        let salt = bench.shared.board().book.salt;
        assert_eq!(bench.shared.board().seen[&provider].1, account_id(&salt, provider, &c));
        assert_nothing_from_a(&bench.shown());
    }

    #[test]
    fn a_result_is_checked_again_if_readings_are_withdrawn_while_it_settles() {
        for (provider, a, b) in accounts() {
            for switched in [false, true] {
                let bench = Bench::new(provider, "");
                let (shared, b) = (Arc::clone(&bench.shared), b.clone());
                let end = bench.poll_with(&a, move |fake, _| {
                    let (shared, mut left) = (Arc::clone(&shared), 3);
                    *fake.on_look.lock().unwrap() = Some(Box::new(move || {
                        if left > 0 {
                            left -= 1;
                            shared.withdraw(provider);
                        }
                    }));
                    if switched {
                        fake.sign_in(&b);
                    }
                    Some(codex_reading())
                });
                if switched {
                    assert_eq!(end, PollEnd::AccountChanged);
                    assert_nothing_from_a(&bench.shown());
                } else {
                    assert_eq!(end, PollEnd::Settled);
                    assert_eq!(bench.shown().windows.len(), 2);
                    assert!(!bench.shared.board().wanted.contains(&provider));
                }
            }
        }
    }

    #[test]
    fn our_own_token_renewal_keeps_the_reading_but_a_foreign_one_does_not() {
        let opaque = |token: &str| {
            json!({"tokens": {"access_token": "x", "refresh_token": token, "account_id": "ws"}})
        };
        for (provider, old, new) in [
            (AiProvider::Claude, claude_doc("ra"), claude_doc("ra-2")),
            (AiProvider::Codex, opaque("ra"), opaque("ra-2")),
        ] {
            // Renewed by ChalzDock, seen by a check before the request ended, then it failed.
            let bench = Bench::new(provider, "");
            bench.poll(&old, codex_reading());
            let (shared, renewed) = (Arc::clone(&bench.shared), new.clone());
            let end = bench.poll_with(&old, move |fake, renewing| {
                renewing(&renewed);
                fake.sign_in(&renewed);
                assert!(!shared.check(fake, fake.provider));
                Some(offline())
            });
            assert_eq!(end, PollEnd::Failed);
            assert_eq!(bench.shown().windows.len(), 2);
            let bench = bench.restart();
            bench.poll(&new, offline());
            assert_eq!(bench.shown().windows.len(), 2);

            // Replaced by another program: nothing proves it is the same account.
            let bench = Bench::new(provider, "");
            bench.poll(&old, codex_reading());
            bench.poll(&new, offline());
            assert_nothing_from_a(&bench.shown());

            // Renewed, but someone else signed in before the result arrived.
            let bench = Bench::new(provider, "");
            let renewed = new.clone();
            let end = bench.poll_with(&old, move |fake, renewing| {
                renewing(&renewed);
                fake.sign_in(&json!({"tokens": {"access_token": "b"}, "claudeAiOauth": {"accessToken": "b"}}));
                Some(codex_reading())
            });
            assert_eq!(end, PollEnd::AccountChanged);
            assert_nothing_from_a(&bench.shown());
        }
    }

    #[test]
    fn codex_accounts_differ_by_user_and_workspace_but_not_by_token() {
        let salt = [7; 32];
        let id = |doc: &Value| account_id(&salt, AiProvider::Codex, doc);
        let base = id(&codex_doc("user-a", "ws-a", "r1"));
        assert!(base.is_some());
        assert_eq!(base, id(&codex_doc("user-a", "ws-a", "r2")));
        assert_ne!(base, id(&codex_doc("user-b", "ws-a", "r1")));
        assert_ne!(base, id(&codex_doc("user-a", "ws-b", "r1")));
        assert_eq!(id(&json!({"tokens": {"access_token": ""}})), None);
        assert_eq!(id(&json!({})), None);
        // Joined fields cannot be shifted into each other.
        assert_ne!(id(&codex_doc("ab", "c", "r")), id(&codex_doc("a", "bc", "r")));
    }

    #[test]
    fn codex_accounts_without_a_subject_still_differ_by_workspace() {
        let salt = [7; 32];
        let id = |doc: &Value| account_id(&salt, AiProvider::Codex, doc).unwrap();
        // Opaque tokens, and a readable one that names no subject.
        for access in ["opaque".to_string(), format!("h.{}.s", URL_SAFE_NO_PAD.encode("{}"))] {
            for refresh in [Some("r1"), None] {
                let doc = |workspace: Option<&str>| {
                    json!({"tokens": {"access_token": access, "refresh_token": refresh, "account_id": workspace}})
                };
                let ids = [id(&doc(Some("ws-a"))), id(&doc(Some("ws-b"))), id(&doc(None))];
                assert!(ids[0] != ids[1] && ids[0] != ids[2] && ids[1] != ids[2]);
                assert_eq!(ids[0], id(&doc(Some("ws-a"))));
                assert_eq!(ids[2], id(&doc(None)));
                assert_eq!(ids[2], id(&doc(Some(""))));
            }
        }
        let token = |t: &str| id(&json!({"tokens": {"access_token": "x", "refresh_token": t, "account_id": "ws"}}));
        assert_eq!(token("r1"), token("r1"));
        assert_ne!(token("r1"), token("r2"));

        // The same token pointed at another workspace, offline.
        let doc = |ws: &str| json!({"tokens": {"access_token": "x", "refresh_token": "r", "account_id": ws}});
        let bench = Bench::new(AiProvider::Codex, "");
        bench.poll(&doc("ws-a"), codex_reading());
        bench.poll(&doc("ws-b"), offline());
        assert_nothing_from_a(&bench.shown());
    }

    #[test]
    fn unbound_or_foreign_cache_files_load_nothing_and_are_rewritten() {
        let entry = r#""plan":"pro","observed_at":1798459200,"windows":[
            {"group":null,"label":"Weekly","used":0.15,"resets_at":1798459260}]"#;
        for raw in [
            // Released versions, the previous build of this feature, and a binding without a salt.
            r#"{"claude:default":{"plan":"pro","updated_label":"09:15 AM","windows":[
                {"group":null,"label":"Weekly","used":0.15,"reset_text":"Resets 2026-12-31 09:00"}]}}"#
                .to_string(),
            format!(r#"{{"claude:default":{{{entry}}}}}"#),
            format!(r#"{{"claude:default":{{"account":"x",{entry}}}}}"#),
            format!(r#"{{"salt":"short","claude:default":{{"account":"x",{entry}}}}}"#),
        ] {
            let bench = Bench::new(AiProvider::Claude, &raw);
            assert_eq!(bench.saved_readings(), 0);
            assert!(bench.shared.board().book.dirty, "{raw}");
            bench.poll(&claude_doc("ra"), offline());
            assert_nothing_from_a(&bench.shown());
        }
        assert!(QuotaBook::parse("not json").outcomes.is_empty());
        assert_ne!(QuotaBook::parse("").salt, QuotaBook::parse("").salt);
    }

    #[test]
    fn unsupported_cache_entries_do_not_invalidate_a_bound_reading() {
        let (provider, a, _) = accounts()[0].clone();
        let bench = Bench::new(provider, "");
        bench.poll(&a, codex_reading());
        let mut file = bench.saved();
        file["retired:default"] = json!({"obsolete": true});
        let bench = Bench::new(provider, &file.to_string());
        bench.poll(&a, offline());
        assert_eq!(bench.shown().windows.len(), 2);
    }

    #[test]
    fn the_cache_file_holds_no_token_user_or_workspace() {
        for (provider, a, _) in accounts() {
            let bench = Bench::new(provider, "");
            bench.poll(&a, codex_reading());
            let file = bench.saved().to_string();
            for secret in ["user-a", "ws-a", "access-ra", "\"ra\"", &jwt("user-a")] {
                assert!(!file.contains(secret), "{provider:?} leaked {secret}");
            }
        }
    }

    #[test]
    fn switching_or_removing_a_slot_withdraws_its_reading() {
        let (provider, a, b) = accounts()[0].clone();
        let bench = Bench::new(provider, "");
        bench.poll(&a, codex_reading());
        bench.fake.select("acc-2");
        bench.poll(&b, offline());
        assert_nothing_from_a(&bench.shown());
        assert_eq!(bench.shared.board().states.len(), 1);

        // Back to the first slot: its account still matches, so its reading returns.
        bench.fake.select("default");
        assert!(bench.check());
        assert_eq!(bench.shown().windows.len(), 2);

        // Removed while its request was running.
        bench.fake.select("acc-2");
        let end = bench.poll_with(&b, |fake, _| {
            fake.remove("acc-2");
            Some(codex_reading())
        });
        assert_eq!(end, PollEnd::AccountChanged);
        let board = bench.shared.board();
        assert!(board.states.keys().all(|(_, id)| id == "default"));
        assert!(board.book.outcomes.keys().all(|(_, id)| id == "default"));
    }

    // ---- Both real threads, with a provider that answers only when told to ----

    struct Threads {
        manager: ManuallyDrop<AiQuotaManager>,
        fake: Arc<Fake>,
        reply: ManuallyDrop<Sender<ProviderUsageState>>,
        cache: PathBuf,
    }

    /// Ends both threads before deleting their cache, or they could write it again.
    fn shut_down(manager: AiQuotaManager) {
        let cache = manager.shared.cache.clone();
        let shared = Arc::downgrade(&manager.shared);
        drop(manager);
        let start = Instant::now();
        while shared.upgrade().is_some() && start.elapsed() < Duration::from_secs(5) {
            thread::sleep(Duration::from_millis(1));
        }
        let _ = fs::remove_file(cache);
    }

    fn temp_cache() -> PathBuf {
        let mut random = [0; 16];
        getrandom::getrandom(&mut random).unwrap();
        let name = format!("chalzdock-quota-{:032x}.json", u128::from_le_bytes(random));
        std::env::temp_dir().join(name)
    }

    impl Drop for Threads {
        fn drop(&mut self) {
            // Neither is used again. Without the sender, a hanging request ends as offline.
            let manager = unsafe {
                ManuallyDrop::drop(&mut self.reply);
                ManuallyDrop::take(&mut self.manager)
            };
            shut_down(manager);
        }
    }

    impl Threads {
        fn start(provider: AiProvider, doc: &Value) -> Self {
            Self::start_fake(Fake::new(provider), doc)
        }

        /// Credentials in a real file that Windows can report on.
        fn start_on_disk(provider: AiProvider, doc: &Value) -> Self {
            let temp = Some(TempSlot::new(provider, doc));
            Self::start_fake(Fake { temp, ..Fake::new(provider) }, doc)
        }

        fn start_fake(fake: Fake, doc: &Value) -> Self {
            let cache = temp_cache();
            let fake = Arc::new(fake);
            fake.sign_in(doc);
            let (reply, replies) = channel();
            let replies = Mutex::new(replies);
            fake.answer(move |_, _| Some(replies.lock().unwrap().recv().unwrap_or_else(|_| offline())));
            let accounts: Arc<dyn Accounts> = fake.clone();
            let manager = AiQuotaManager::start_with(accounts, cache.clone());
            let (manager, reply) = (ManuallyDrop::new(manager), ManuallyDrop::new(reply));
            Self { manager, fake, reply, cache }
        }

        fn shown(&self) -> ProviderUsageState {
            let id = self.fake.disk.lock().unwrap().0.clone();
            self.manager.get_state(self.fake.provider, &id)
        }

        fn wait(&self, what: &str, done: impl Fn(&Self) -> bool) {
            let start = Instant::now();
            while !done(self) {
                assert!(start.elapsed() < Duration::from_secs(10), "timed out: {what}");
                thread::sleep(Duration::from_millis(2));
            }
        }

        /// Answers the first request with a reading of account A.
        fn with_reading(self) -> Self {
            self.reply.send(codex_reading()).unwrap();
            self.wait("first reading", |t| t.shown().windows.len() == 2 && !t.shown().loading);
            self
        }

        /// Leaves a second request hanging.
        fn with_hanging_request(self) -> Self {
            self.manager.request_refresh(self.fake.provider);
            self.wait("second request", |t| t.fake.fetches() == 2);
            self
        }

        fn with_blocked_request(provider: AiProvider, doc: &Value) -> Self {
            Self::start(provider, doc).with_reading().with_hanging_request()
        }

        /// Opens a view and waits until the same account's reading is back.
        fn open_and_restore(&self) {
            let before = self.fake.looks();
            self.manager.surfaces_changed(true, true);
            // One read per provider, each made after its watch is in place.
            self.wait("the check", |t| t.fake.looks() >= before + 2);
            self.wait("the reading", |t| t.shown().windows.len() == 2);
        }

        /// Credential reads once everything started earlier has come to rest.
        fn settled_looks(&self) -> u64 {
            let mut looks = self.fake.looks();
            loop {
                thread::sleep(Duration::from_millis(150));
                match self.fake.looks() {
                    now if now == looks => return looks,
                    now => looks = now,
                }
            }
        }
    }

    #[test]
    fn reopening_while_a_request_hangs_hides_the_old_account_at_once_and_for_good() {
        for (provider, a, b) in accounts() {
            let t = Threads::with_blocked_request(provider, &a);
            t.fake.sign_in(&b);
            // Hub, then the AI page: nothing of A in either first frame.
            for _ in 0..2 {
                t.manager.surfaces_changed(true, true);
                assert_nothing_from_a(&t.shown());
            }
            t.wait("the check", |t| t.manager.shared.board().wanted.contains(&provider));
            assert_nothing_from_a(&t.shown());
            // The erased reading leaves the disk while the request still hangs.
            t.wait("the cache", |t| {
                fs::read_to_string(&t.cache).is_ok_and(|raw| !raw.contains("observed_at"))
            });

            // The answer for A arrives, and B gets a request of its own.
            t.reply.send(codex_reading()).unwrap();
            t.wait("a request for B", |t| t.fake.fetches() == 3);
            assert_nothing_from_a(&t.shown());
            assert!(t.shown().loading);
            t.reply.send(offline()).unwrap();
            t.wait("B's failure", |t| t.shown().failure.is_some());
            assert_nothing_from_a(&t.shown());
        }
    }

    #[test]
    fn a_cli_switch_or_sign_out_is_noticed_while_the_page_stays_open_and_a_request_hangs() {
        for (provider, a, b) in accounts() {
            for sign_out in [false, true] {
                let t = Threads::start_on_disk(provider, &a).with_reading().with_hanging_request();
                t.open_and_restore();
                if sign_out {
                    fs::remove_file(t.fake.credential_file(provider)).unwrap();
                } else {
                    t.fake.sign_in(&b);
                }
                // Nothing here tells the manager: Windows does.
                t.wait("the change", |t| t.shown().windows.is_empty());
                assert_eq!(t.fake.fetches(), 2, "the request still hangs");
                t.wait("the cache", |t| {
                    fs::read_to_string(&t.cache).is_ok_and(|raw| !raw.contains("observed_at"))
                });

                t.reply.send(codex_reading()).unwrap();
                t.reply.send(offline()).unwrap();
                t.wait("the next account", |t| {
                    let st = t.shown();
                    st.failure.is_some() || st.needs_sign_in
                });
                assert_nothing_from_a(&t.shown());
            }
        }
    }

    #[test]
    fn credentials_are_not_read_while_nothing_happens() {
        let (provider, a, b) = accounts()[1].clone();
        let idle = |watching: bool| {
            let (a, b) = (a.clone(), b.clone());
            move || {
                let t = Threads::start_on_disk(provider, &a).with_reading();
                t.manager.surfaces_changed(watching, watching);
                let before = t.settled_looks();
                let folder = t.fake.credential_file(provider).with_file_name("history.jsonl");
                let start = Instant::now();
                // Past the former ticks of one and five seconds, with the CLI busy next door.
                while start.elapsed() < Duration::from_millis(5500) {
                    fs::write(&folder, format!("{:?}", start.elapsed())).unwrap();
                    thread::sleep(Duration::from_millis(20));
                }
                let reads = t.fake.looks() - before;
                println!("idle credential reads in 5.5 s, on screen: {watching}: {reads}");
                assert_eq!(reads, 0);
                assert_eq!(t.fake.fetches(), 1);
                if watching {
                    return;
                }
                // Off screen even a switch is left alone, until something opens.
                t.fake.sign_in(&b);
                assert_eq!(t.settled_looks(), before);
                t.manager.surfaces_changed(true, true);
                assert_nothing_from_a(&t.shown());
                t.wait("a request for B", |t| t.fake.fetches() == 2);
                assert_nothing_from_a(&t.shown());
            }
        };
        thread::scope(|s| {
            s.spawn(idle(true));
            s.spawn(idle(false));
        });
    }

    #[test]
    fn closing_the_last_view_or_the_manager_releases_the_folder_and_threads() {
        let (provider, a, _) = accounts()[0].clone();
        let t = Threads::start_on_disk(provider, &a).with_reading();
        let folder = t.fake.credential_file(provider).parent().unwrap().to_path_buf();
        // Possible only while nobody else has the folder open.
        let free = || {
            use std::os::windows::fs::OpenOptionsExt;
            const LIST: u32 = 1;
            const BACKUP_SEMANTICS: u32 = 0x0200_0000;
            fs::OpenOptions::new()
                .access_mode(LIST)
                .share_mode(0)
                .custom_flags(BACKUP_SEMANTICS)
                .open(&folder)
                .is_ok()
        };
        for _ in 0..20 {
            t.open_and_restore();
            assert!(!free());
            t.manager.surfaces_changed(false, false);
            t.wait("the folder", |_| free());
        }
        assert_eq!(t.fake.fetches(), 1);

        // Shut down while watching.
        let fake = Arc::new(Fake { temp: Some(TempSlot::new(provider, &a)), ..Fake::new(provider) });
        let folder = fake.credential_file(provider).parent().unwrap().to_path_buf();
        let cache = temp_cache();
        let manager = AiQuotaManager::start_with(fake.clone(), cache.clone());
        manager.surfaces_changed(true, true);
        let shared = Arc::downgrade(&manager.shared);
        thread::sleep(Duration::from_millis(50));
        drop(manager);
        t.wait("both threads", |_| shared.upgrade().is_none() && Arc::strong_count(&fake) == 1);
        fs::remove_dir_all(&folder).unwrap();
        assert!(!folder.exists());
        let _ = fs::remove_file(cache);
    }

    #[test]
    fn reopening_with_the_same_account_restores_the_reading_without_a_request() {
        for (provider, a, _) in accounts() {
            let t = Threads::with_blocked_request(provider, &a);
            // While the request hangs, and many times in a row.
            for _ in 0..50 {
                t.manager.surfaces_changed(true, true);
            }
            t.wait("the reading", |t| t.shown().windows.len() == 2);
            assert_eq!(t.fake.fetches(), 2);

            // The late answer is for the account still in place, so it is not wasted.
            let mut newer = codex_reading();
            newer.observed_at = Some(NOW + 60);
            t.reply.send(newer).unwrap();
            t.wait("the late answer", |t| t.shown().observed_at == Some(NOW + 60));

            for _ in 0..50 {
                t.manager.surfaces_changed(false, false);
                t.manager.surfaces_changed(true, true);
            }
            t.wait("the reading again", |t| t.shown().windows.len() == 2 && !t.shown().loading);
            thread::sleep(Duration::from_millis(100));
            assert_eq!(t.fake.fetches(), 2, "no extra request");
            assert!(!t.shown().stale);
        }
    }

    #[test]
    fn removing_the_account_during_its_request_leaves_nothing_behind() {
        let (provider, a, b) = accounts()[0].clone();
        let t = Threads::start(provider, &a);
        t.fake.select("acc-2");
        t.fake.sign_in(&b);
        t.manager.account_changed(provider);
        t.wait("the first request", |t| t.fake.fetches() >= 1);
        t.fake.remove("acc-2");
        t.manager.account_changed(provider);
        for _ in 0..3 {
            let _ = t.reply.send(offline());
        }
        t.wait("the default slot", |t| t.shown().failure.is_some());
        assert_nothing_from_a(&t.manager.get_state(provider, "acc-2"));
        assert!(t.manager.shared.board().states.keys().all(|(_, id)| id == "default"));
    }

    // ---- Renewal through the real request code, on synthetic files ----

    struct TempSlot(AccountSlot);

    impl TempSlot {
        fn new(provider: AiProvider, doc: &Value) -> Self {
            let mut random = [0; 16];
            getrandom::getrandom(&mut random).unwrap();
            let name = format!("chalzdock-slot-{:032x}", u128::from_le_bytes(random));
            let dir = std::env::temp_dir().join(name);
            fs::create_dir(&dir).unwrap();
            let slot = AccountSlot { cred_dir: Some(dir), ..slot("default") };
            let temp = Self(slot);
            temp.write(provider, doc);
            temp
        }

        fn path(&self, provider: AiProvider) -> PathBuf {
            AiAccountStore::credential_file_path(provider, &self.0)
        }

        fn write(&self, provider: AiProvider, doc: &Value) {
            fs::write(self.path(provider), doc.to_string()).unwrap();
        }
    }

    impl Drop for TempSlot {
        fn drop(&mut self) {
            if let Some(dir) = &self.0.cred_dir {
                let _ = fs::remove_dir_all(dir);
            }
        }
    }

    /// Real files and request code. `during` runs while the renewal request is on its way.
    struct Files {
        provider: AiProvider,
        temp: TempSlot,
        during: Box<dyn Fn(&TempSlot) + Send + Sync>,
        online: AtomicBool,
    }

    impl Accounts for Files {
        fn credential_file(&self, provider: AiProvider) -> PathBuf {
            match provider == self.provider {
                true => self.temp.path(provider),
                false => PathBuf::new(),
            }
        }

        fn look(&self, provider: AiProvider) -> Look {
            if provider != self.provider {
                return Look { slots: vec![slot("default")], slot: slot("default"), creds: None };
            }
            let slot = self.temp.0.clone();
            Look { slots: vec![slot.clone()], creds: read_credentials(provider, &slot), slot }
        }

        fn fetch(
            &self,
            provider: AiProvider,
            slot: &AccountSlot,
            creds: &Credentials,
            renewing: &dyn Fn(&Value),
        ) -> Option<ProviderUsageState> {
            let http = |method: &str, _: &str, headers: &[(&str, &str)], _: Option<&[u8]>| {
                let ok = |status, body: &str| Ok(winhttp::HttpResponse { status, body: body.into() });
                if method == "POST" {
                    (self.during)(&self.temp);
                    return ok(200, r#"{"access_token":"new","refresh_token":"new-r","expires_in":3600}"#);
                }
                if !self.online.load(Ordering::SeqCst) {
                    return Err("offline".into());
                }
                if headers[0].1 != "Bearer new" {
                    return ok(401, "");
                }
                ok(200, r#"{"plan_type":"plus","rate_limit":{"primary_window":{"used_percent":12}},
                    "five_hour":{"utilization":12}}"#)
            };
            fetch_usage(provider, slot, creds, &http, renewing)
        }
    }

    fn expired(provider: AiProvider, token: &str, workspace: &str) -> Value {
        match provider {
            AiProvider::Codex => json!({"keep": 1, "tokens": {
                "access_token": "old", "refresh_token": token, "account_id": workspace}}),
            AiProvider::Claude => json!({"keep": 1, "claudeAiOauth": {
                "accessToken": "old", "refreshToken": token, "expiresAt": 1,
                "subscriptionType": workspace}}),
        }
    }

    #[test]
    fn a_renewal_is_saved_and_its_reading_survives_going_offline() {
        for provider in AiProvider::ALL {
            let files = Files {
                provider,
                temp: TempSlot::new(provider, &expired(provider, "r", "pro")),
                during: Box::new(|_| {}),
                online: AtomicBool::new(true),
            };
            let bench = Bench::new(provider, "");
            assert_eq!(poll(&bench.shared, &files, provider), PollEnd::Settled);
            let creds = read_credentials(provider, &files.temp.0).unwrap();
            assert_eq!(creds.doc["keep"], 1);
            let auth = sign_in_part(provider, &creds.doc).unwrap();
            assert_eq!(text(auth, &["accessToken", "access_token"]), Some("new"));
            assert_eq!(text(auth, &["refreshToken", "refresh_token"]), Some("new-r"));

            files.online.store(false, Ordering::SeqCst);
            assert!(!bench.shared.check(&files, provider), "still the same account");
            assert_eq!(poll(&bench.shared, &files, provider), PollEnd::Failed);
            let st = bench.shown();
            assert!(st.windows.len() == 1 && st.stale);
            if provider == AiProvider::Claude {
                assert_eq!(st.plan.as_deref(), Some("pro"));
            }
        }
    }

    #[test]
    fn our_own_renewal_does_not_set_off_another_request_when_its_file_change_is_reported() {
        for provider in AiProvider::ALL {
            let (renewals, gate) = (Arc::new(AtomicU64::new(0)), Arc::new(AtomicBool::new(false)));
            let (count, open) = (Arc::clone(&renewals), Arc::clone(&gate));
            let files = Files {
                provider,
                temp: TempSlot::new(provider, &expired(provider, "r", "pro")),
                during: Box::new(move |_| {
                    count.fetch_add(1, Ordering::SeqCst);
                    while !open.load(Ordering::SeqCst) {
                        thread::sleep(Duration::from_millis(2));
                    }
                }),
                online: AtomicBool::new(true),
            };
            let manager = AiQuotaManager::start_with(Arc::new(files), temp_cache());
            // The watch is in place before the renewal is written.
            thread::sleep(Duration::from_millis(100));
            manager.surfaces_changed(true, true);
            thread::sleep(Duration::from_millis(100));
            gate.store(true, Ordering::SeqCst);

            let start = Instant::now();
            while manager.get_state(provider, "default").windows.is_empty() {
                assert!(start.elapsed() < Duration::from_secs(10));
                thread::sleep(Duration::from_millis(2));
            }
            thread::sleep(Duration::from_millis(200));
            let version = manager.version();
            thread::sleep(Duration::from_millis(200));
            assert_eq!(manager.version(), version, "came to rest");
            assert_eq!(renewals.load(Ordering::SeqCst), 1);
            let st = manager.get_state(provider, "default");
            assert!(st.windows.len() == 1 && !st.loading && !st.stale);
            shut_down(manager);
        }
    }

    #[test]
    fn a_late_renewal_neither_overwrites_nor_reads_for_whoever_signed_in_meanwhile() {
        for provider in AiProvider::ALL {
            let replacements = [
                Some(expired(provider, "other", "pro")),
                // Same token, other workspace or plan.
                Some(expired(provider, "r", "other")),
                // Signed out.
                None,
            ];
            for replacement in replacements {
                let now = replacement.clone();
                let files = Files {
                    provider,
                    temp: TempSlot::new(provider, &expired(provider, "r", "pro")),
                    during: Box::new(move |temp| match &now {
                        Some(doc) => temp.write(provider, doc),
                        None => fs::remove_file(temp.path(provider)).unwrap(),
                    }),
                    online: AtomicBool::new(true),
                };
                let bench = Bench::new(provider, "");
                let end = poll(&bench.shared, &files, provider);
                assert!(matches!(end, PollEnd::AccountChanged | PollEnd::Superseded));
                assert_nothing_from_a(&bench.shown());
                assert!(bench.shared.board().book.outcomes.is_empty());
                let doc = read_credentials(provider, &files.temp.0).map(|c| c.doc);
                assert_eq!(doc, replacement);
            }
        }
    }

    #[test]
    fn readings_go_stale_with_age_sleep_clock_changes_and_passed_deadlines() {
        let st = codex_reading();
        assert!(!st.is_stale_at(NOW));
        assert!(!st.is_stale_at(NOW + FRESH_SECS));
        assert!(st.is_stale_at(NOW + FRESH_SECS + 1));
        assert!(st.is_stale_at(NOW + 8 * 3600), "resumed from sleep");
        assert!(st.is_stale_at(NOW - 3600), "clock moved back");

        let mut due = codex_reading();
        due.windows[0].resets_at = Some(NOW + 10);
        assert!(!due.is_stale_at(NOW + 9));
        assert!(due.is_stale_at(NOW + 10));
        assert!((due.windows[0].used - 0.12).abs() < 1e-4, "no automatic refill");
    }
}

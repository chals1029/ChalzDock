//! Spotlight's on-demand local index. Only the worker touches the filesystem
//! during indexing. Readers keep the previous generation throughout a refresh.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashSet};
use std::ffi::OsString;
use std::fs::{self, File, Metadata};
use std::os::windows::ffi::OsStringExt;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Component, Path, PathBuf, Prefix};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use windows::core::{w, Interface, GUID, HSTRING, PCWSTR};
use windows::Win32::Foundation::HWND;
use windows::Win32::Storage::FileSystem::{
    GetDriveTypeW, FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_OFFLINE,
    FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS, FILE_ATTRIBUTE_RECALL_ON_OPEN,
    FILE_ATTRIBUTE_REPARSE_POINT, FILE_ATTRIBUTE_SYSTEM, FILE_FLAG_BACKUP_SEMANTICS,
    FILE_FLAG_OPEN_NO_RECALL, FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES, FILE_READ_DATA,
    FILE_SHARE_READ, FILE_SHARE_WRITE,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, IPersistFile,
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, STGM_READ,
};
use windows::Win32::UI::Shell::{
    FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_Music, FOLDERID_OneDrive,
    FOLDERID_Pictures, FOLDERID_Recent, FOLDERID_Videos, IShellLinkW, SHGetKnownFolderPath,
    SHOpenFolderAndSelectItems, SHParseDisplayName, ShellExecuteW, ShellLink, KF_FLAG_DONT_VERIFY,
    SLGP_RAWPATH,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

const TTL: Duration = Duration::from_secs(300);
const MAX_DEPTH: usize = 5;
const MAX_ENTRIES: usize = 12_000;
const INDEX_BUDGET: usize = 1_900_000; // Reserve headroom for allocation overhead.
const DRIVE_FIXED: u32 = 3;
const UNSAFE_ATTRS: u32 = FILE_ATTRIBUTE_REPARSE_POINT.0
    | FILE_ATTRIBUTE_OFFLINE.0
    | FILE_ATTRIBUTE_RECALL_ON_OPEN.0
    | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS.0;
const SKIP_ATTRS: u32 = UNSAFE_ATTRS | FILE_ATTRIBUTE_HIDDEN.0 | FILE_ATTRIBUTE_SYSTEM.0;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileSearchHit {
    pub name: String,
    pub path: String,
    pub parent_display: String,
    pub ext: String,
    pub is_dir: bool,
    pub modified_secs: u64,
    pub score: i32,
}

#[derive(Default)]
struct State {
    index: Arc<Vec<IndexedFile>>,
    updated: Option<Instant>,
    indexing: bool,
    version: u64,
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    generation: AtomicU64,
}

pub struct FileSearchService {
    shared: Arc<Shared>,
    extra_roots: Arc<Vec<PathBuf>>,
    standard_roots: bool,
}

impl FileSearchService {
    pub fn new() -> Self {
        Self::with_extra_roots(Vec::new())
    }

    pub fn with_extra_roots(extra_roots: Vec<PathBuf>) -> Self {
        Self {
            shared: Arc::default(),
            extra_roots: Arc::new(extra_roots),
            standard_roots: true,
        }
    }

    /// Call on open. A completed empty scan is also fresh for five minutes.
    pub fn ensure_warm(&self) {
        let generation = {
            let mut state = self.shared.state.lock().unwrap();
            if state.indexing || state.updated.is_some_and(|t| t.elapsed() < TTL) {
                return;
            }
            state.indexing = true;
            self.shared.generation.load(Ordering::Relaxed)
        };
        let shared = self.shared.clone();
        let extra = self.extra_roots.clone();
        let standard = self.standard_roots;
        let spawn = std::thread::Builder::new()
            .name("spotlight-files".into())
            .spawn(move || {
                let cancelled = || shared.generation.load(Ordering::Relaxed) != generation;
                let index = build_index(standard, &extra, &cancelled);
                let mut state = shared.state.lock().unwrap();
                if !cancelled() {
                    let previous = std::mem::replace(&mut state.index, Arc::new(index));
                    state.updated = Some(Instant::now());
                    state.version = state.version.wrapping_add(1);
                    state.indexing = false;
                    drop(state);
                    drop(previous);
                }
            });
        if spawn.is_err() {
            let mut state = self.shared.state.lock().unwrap();
            if self.shared.generation.load(Ordering::Relaxed) == generation {
                state.indexing = false;
            }
        }
    }

    pub fn is_indexing(&self) -> bool {
        self.shared.state.lock().unwrap().indexing
    }

    pub fn index_version(&self) -> u64 {
        self.shared.state.lock().unwrap().version
    }

    /// Explicit eviction invalidates any in-flight build without joining it.
    pub fn release_idle(&self) {
        let mut state = self.shared.state.lock().unwrap();
        if !state.indexing && state.updated.is_none() {
            return;
        }
        self.shared.generation.fetch_add(1, Ordering::Relaxed);
        state.indexing = false;
        state.updated = None;
        if !state.index.is_empty() {
            state.version = state.version.wrapping_add(1);
        }
        let previous = std::mem::take(&mut state.index);
        drop(state);
        drop(previous);
    }

    pub fn search(&self, query: &str, max_results: usize) -> Vec<FileSearchHit> {
        let query = query.trim();
        if max_results == 0 || query.chars().nth(1).is_none() {
            return Vec::new();
        }
        let index = self.shared.state.lock().unwrap().index.clone();
        if index.is_empty() {
            self.ensure_warm();
            return Vec::new();
        }
        search_index(&index, query, max_results)
    }
}

impl Drop for FileSearchService {
    fn drop(&mut self) {
        self.shared.generation.fetch_add(1, Ordering::Relaxed);
    }
}

fn known_folder(id: &GUID) -> Option<PathBuf> {
    unsafe {
        // Redirected known folders can be UNC. Don't let the shell probe them.
        let raw = SHGetKnownFolderPath(id, KF_FLAG_DONT_VERIFY, None).ok()?;
        let path = OsString::from_wide(raw.as_wide());
        CoTaskMemFree(Some(raw.0.cast()));
        Some(path.into())
    }
}

fn local_drive(path: &Path) -> Option<u8> {
    let mut parts = path.components();
    let Component::Prefix(prefix) = parts.next()? else {
        return None;
    };
    let Prefix::Disk(letter) = prefix.kind() else {
        return None;
    };
    if parts.next() != Some(Component::RootDir)
        || !parts.all(|part| {
            let Component::Normal(name) = part else {
                return false;
            };
            name.to_str().is_some_and(|s| {
                !s.ends_with([' ', '.'])
                    && !s.contains([':', '"', '<', '>', '|', '*', '?'])
                    && !s.chars().any(char::is_control)
            })
        })
    {
        return None;
    }
    Some(letter)
}

fn pin(path: &Path, editable_file: bool) -> Option<(File, Metadata)> {
    // Attribute-only handles don't enforce sharing. FILE_READ_DATA is also
    // FILE_LIST_DIRECTORY for folders. Delete sharing would permit replacement.
    let share = if editable_file {
        FILE_SHARE_READ | FILE_SHARE_WRITE
    } else {
        FILE_SHARE_READ
    };
    let file = File::options()
        .access_mode((FILE_READ_ATTRIBUTES | FILE_READ_DATA).0)
        .share_mode(share.0)
        .custom_flags(
            (FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_OPEN_NO_RECALL)
                .0,
        )
        .open(path)
        .ok()?;
    let meta = file.metadata().ok()?;
    (meta.file_attributes() & UNSAFE_ATTRS == 0 && (!editable_file || meta.is_file()))
        .then_some((file, meta))
}

struct LocalPath {
    path: PathBuf,
    meta: Metadata,
    _pins: Vec<File>,
}

fn checked_local(path: &Path) -> Option<LocalPath> {
    let drive = local_drive(path)?;
    let root = [drive as u16, b':' as u16, b'\\' as u16, 0];
    if unsafe { GetDriveTypeW(PCWSTR(root.as_ptr())) } != DRIVE_FIXED {
        return None;
    }
    // Even canonicalize() can follow an intermediate junction onto a share.
    let mut pins = Vec::new();
    let ancestors: Vec<_> = path.ancestors().skip(1).collect();
    for ancestor in ancestors.into_iter().rev() {
        let (handle, meta) = pin(ancestor, false)?;
        if !meta.is_dir() {
            return None;
        }
        pins.push(handle);
    }
    let leaf = fs::symlink_metadata(path).ok()?;
    if leaf.file_attributes() & UNSAFE_ATTRS != 0 {
        return None;
    }
    let (handle, meta) = pin(path, leaf.is_file())?;
    pins.push(handle);
    let canonical = fs::canonicalize(path).ok()?;
    let text = canonical.to_str()?;
    let path = PathBuf::from(text.strip_prefix(r"\\?\").unwrap_or(text));
    (local_drive(&path)? == drive).then_some(LocalPath {
        path,
        meta,
        _pins: pins,
    })
}

fn skip_directory(name: &str) -> bool {
    const NOISE: &[&str] = &[
        "node_modules",
        ".git",
        "target",
        "dist",
        "build",
        "__pycache__",
        ".venv",
        "venv",
        ".cache",
        "AppData",
        "$RECYCLE.BIN",
        "System Volume Information",
        ".vs",
        ".idea",
        "obj",
        "bin",
    ];
    NOISE.iter().any(|skip| name.eq_ignore_ascii_case(skip))
}

fn parent_display(parent: &Path, home: Option<&Path>) -> String {
    if let Some(home) = home {
        if parent == home {
            return "~".into();
        }
        if let Ok(relative) = parent.strip_prefix(home) {
            return relative.to_string_lossy().into_owned();
        }
    }
    let mut parts = parent
        .components()
        .rev()
        .take_while(|c| matches!(c, Component::Normal(_)))
        .take(2)
        .collect::<Vec<_>>();
    if parts.is_empty() {
        return parent.to_string_lossy().into_owned();
    }
    parts.reverse();
    let short: PathBuf = parts.into_iter().collect();
    short.to_string_lossy().into_owned()
}

// The parent is shared by all siblings. Keep folded text ready for keystrokes,
// and postpone extension extraction and full-path allocation until the top K.
struct Directory {
    path: Box<str>,
    display: Box<str>,
    folded: Box<str>,
    mask: u64,
}

impl Directory {
    fn new(path: &Path, home: Option<&Path>) -> Self {
        let display = parent_display(path, home);
        let folded = home
            .and_then(|h| path.strip_prefix(h).ok())
            .unwrap_or(path)
            .to_string_lossy()
            .to_lowercase();
        Self {
            path: path.to_string_lossy().into(),
            display: display.into(),
            mask: mask(&folded),
            folded: folded.into(),
        }
    }

    fn bytes(&self) -> usize {
        size_of::<Self>() + self.path.len() + self.display.len() + self.folded.len() + 96
    }
}

struct IndexedFile {
    parent: Arc<Directory>,
    // Original and folded name in one allocation, split at name_len.
    text: Box<str>,
    name_len: u16,
    mask: u64,
    pairs: u64,
    word_starts: u32,
    modified_secs: u64,
    is_dir: bool,
}

impl IndexedFile {
    fn new(parent: Arc<Directory>, name: &str, is_dir: bool, modified_secs: u64) -> Self {
        let folded = name.to_lowercase();
        let mut word_starts = 0;
        let mut boundary = false;
        for (at, c) in folded.char_indices() {
            if boundary {
                word_starts |= 1 << (folded.as_bytes()[at] & 31);
            }
            boundary = !c.is_alphanumeric();
        }
        Self {
            parent,
            text: format!("{name}{folded}").into(),
            // A Windows filename component is at most 255 UTF-16 code units.
            name_len: name.len() as u16,
            mask: mask(&folded),
            pairs: pair_mask(&folded),
            word_starts,
            modified_secs,
            is_dir,
        }
    }

    fn name(&self) -> &str {
        &self.text[..self.name_len as usize]
    }

    fn hit(&self, score: i32) -> FileSearchHit {
        let name = self.name();
        FileSearchHit {
            name: name.into(),
            path: Path::new(&*self.parent.path)
                .join(name)
                .to_string_lossy()
                .into_owned(),
            parent_display: self.parent.display.to_string(),
            ext: if self.is_dir {
                String::new()
            } else {
                Path::new(name)
                    .extension()
                    .and_then(|e| e.to_str())
                    .unwrap_or("")
                    .to_lowercase()
            },
            is_dir: self.is_dir,
            modified_secs: self.modified_secs,
            score,
        }
    }
}

struct Builder<'a> {
    files: Vec<IndexedFile>,
    roots: HashSet<String>,
    recent: HashSet<String>,
    home: Option<PathBuf>,
    bytes_left: usize,
    limit: usize,
    cancelled: &'a dyn Fn() -> bool,
}

impl<'a> Builder<'a> {
    fn new(cancelled: &'a dyn Fn() -> bool) -> Self {
        Self {
            files: Vec::new(),
            roots: HashSet::new(),
            recent: HashSet::new(),
            home: std::env::var_os("USERPROFILE").map(PathBuf::from),
            bytes_left: INDEX_BUDGET,
            limit: MAX_ENTRIES,
            cancelled,
        }
    }

    fn full(&self) -> bool {
        self.files.len() >= self.limit || self.bytes_left == 0 || (self.cancelled)()
    }

    fn add(&mut self, parent: &Arc<Directory>, name: &str, meta: &Metadata) {
        let modified = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map_or(0, |t| t.as_secs());
        let first = Arc::strong_count(parent) == 1;
        let file = IndexedFile::new(parent.clone(), name, meta.is_dir(), modified);
        let bytes = size_of::<IndexedFile>()
            + file.text.len()
            + 24
            + if first { parent.bytes() } else { 0 };
        self.bytes_left = self.bytes_left.saturating_sub(bytes);
        if self.bytes_left > 0 {
            self.files.push(file);
        }
    }

    fn add_roots(&mut self, paths: impl IntoIterator<Item = PathBuf>) {
        let mut roots = Vec::new();
        for path in paths {
            if self.full() {
                return;
            }
            let Some(root) = checked_local(&path) else {
                continue;
            };
            if root.meta.is_dir()
                && (root.path.parent().is_none() || root.meta.file_attributes() & SKIP_ATTRS == 0)
                && self
                    .roots
                    .insert(root.path.to_string_lossy().to_lowercase())
            {
                roots.push(root);
            }
        }
        for root in roots {
            if self.full() {
                break;
            }
            self.walk(&root.path, 0);
        }
    }

    fn walk(&mut self, path: &Path, depth: usize) {
        let Ok(entries) = fs::read_dir(path) else {
            return;
        };
        let parent = Arc::new(Directory::new(path, self.home.as_deref()));
        let mut children = Vec::new();
        for entry in entries.flatten() {
            if self.full() {
                return;
            }
            // On Windows DirEntry metadata comes from the directory enumeration.
            let Ok(meta) = entry.metadata() else { continue };
            if meta.file_attributes() & SKIP_ATTRS != 0 {
                continue;
            }
            let os_name = entry.file_name();
            let Some(name) = os_name.to_str() else {
                continue;
            };
            if meta.is_dir() {
                if skip_directory(name) {
                    continue;
                }
                if depth + 1 < MAX_DEPTH {
                    let child = entry.path();
                    if !self.roots.contains(&child.to_string_lossy().to_lowercase()) {
                        children.push(child);
                    }
                }
            } else if Path::new(name)
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("lnk"))
            {
                // Only Recent shortcuts are ingested, and only as verified targets.
                continue;
            }
            if self.recent.is_empty()
                || !self
                    .recent
                    .contains(&entry.path().to_string_lossy().to_lowercase())
            {
                self.add(&parent, name, &meta);
            }
        }
        for child in children {
            if self.full() {
                break;
            }
            let Some((_pin, meta)) = pin(&child, false) else {
                continue;
            };
            if meta.is_dir() && meta.file_attributes() & SKIP_ATTRS == 0 {
                self.walk(&child, depth + 1);
            }
        }
    }

    fn add_recent(&mut self, recent: &Path) {
        let Some(root) = checked_local(recent) else {
            return;
        };
        let Ok(entries) = fs::read_dir(&root.path) else {
            return;
        };
        for entry in entries.flatten() {
            if self.full() {
                break;
            }
            let path = entry.path();
            if !path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("lnk"))
            {
                continue;
            }
            let Ok(meta) = entry.metadata() else { continue };
            if !meta.is_file() || meta.file_attributes() & SKIP_ATTRS != 0 {
                continue;
            }
            let Some((_pin, _)) = pin(&path, false) else {
                continue;
            };
            let Some(target) = raw_link_target(&path).and_then(|p| checked_local(&p)) else {
                continue;
            };
            if target.meta.file_attributes() & SKIP_ATTRS != 0
                || target
                    .path
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("lnk"))
                || !self
                    .recent
                    .insert(target.path.to_string_lossy().to_lowercase())
            {
                continue;
            }
            if let (Some(parent), Some(name)) = (
                target.path.parent(),
                target.path.file_name().and_then(|n| n.to_str()),
            ) {
                let dir = Arc::new(Directory::new(parent, self.home.as_deref()));
                self.add(&dir, name, &target.meta);
            }
        }
    }
}

fn raw_link_target(path: &Path) -> Option<PathBuf> {
    // Never call Resolve, request find data, or follow the link's arguments.
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let file: IPersistFile = link.cast().ok()?;
        file.Load(&HSTRING::from(path.as_os_str()), STGM_READ)
            .ok()?;
        let mut buffer = vec![0; 32_768];
        link.GetPath(&mut buffer, std::ptr::null_mut(), SLGP_RAWPATH.0 as u32)
            .ok()?;
        let end = buffer.iter().position(|&c| c == 0)?;
        Some(OsString::from_wide(&buffer[..end]).into())
    }
}

fn build_index(
    standard: bool,
    extra: &[PathBuf],
    cancelled: &dyn Fn() -> bool,
) -> Vec<IndexedFile> {
    let mut builder = Builder::new(cancelled);
    let mut roots = Vec::new();
    if standard && !cancelled() {
        let initialized = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok() };
        if initialized {
            if let Some(recent) = known_folder(&FOLDERID_Recent) {
                builder.add_recent(&recent);
            }
        }
        for (id, fallback) in [
            (FOLDERID_Desktop, "Desktop"),
            (FOLDERID_Documents, "Documents"),
            (FOLDERID_Downloads, "Downloads"),
            (FOLDERID_Pictures, "Pictures"),
            (FOLDERID_Videos, "Videos"),
            (FOLDERID_Music, "Music"),
            (FOLDERID_OneDrive, "OneDrive"),
        ] {
            if builder.full() {
                break;
            }
            if let Some(path) =
                known_folder(&id).or_else(|| builder.home.as_ref().map(|p| p.join(fallback)))
            {
                roots.push(path);
            }
        }
        if initialized {
            unsafe { CoUninitialize() };
        }
    }
    builder.add_roots(roots.into_iter().chain(extra.iter().cloned()));
    if cancelled() {
        return Vec::new();
    }
    sort_index(&mut builder.files);
    builder.files.shrink_to_fit();
    builder.files
}

// Resolve equal-score, equal-mtime ties once on the worker. Adjacent siblings
// also share a single parent match per query.
fn sort_index(files: &mut [IndexedFile]) {
    files.sort_unstable_by(|a, b| {
        a.parent
            .path
            .cmp(&b.parent.path)
            .then_with(|| a.name().cmp(b.name()))
    });
}

// A collision can only admit an extra candidate. Missing bits rule out
// substrings and fuzzy matches alike before touching the variable-length text.
fn mask(text: &str) -> u64 {
    text.bytes().fold(0, |m, byte| m | (1 << (byte & 63)))
}

fn pair_mask(text: &str) -> u64 {
    text.as_bytes().windows(2).fold(0, |m, pair| {
        m | (1 << ((pair[0].wrapping_mul(31) ^ pair[1]) & 63))
    })
}

struct Token<'a> {
    text: &'a str,
    bits: u64,
    pairs: u64,
    in_parent: bool,
}

#[inline]
fn token_rank(name: &str, file: &IndexedFile, token: &Token<'_>) -> i32 {
    let fallback = if token.in_parent { 200 } else { 0 };
    if file.mask & token.bits != token.bits || name.len() < token.text.len() {
        return fallback;
    }
    let needle = token.text.as_bytes();
    let bytes = name.as_bytes();
    // Short filenames dominate. Scan for the first byte instead of setting up
    // a general substring searcher for each of up to 12,000 rows.
    let mut rank = fallback;
    if file.pairs & token.pairs == token.pairs {
        if bytes.starts_with(needle) {
            return 500;
        }
        for at in 1..=bytes.len() - needle.len() {
            if bytes[at] == needle[0] && bytes[at..].starts_with(needle) {
                // No later occurrence can outrank this one without a word start.
                if file.word_starts & (1 << (needle[0] & 31)) == 0 {
                    return 300;
                }
                if name[..at].ends_with(|c: char| !c.is_alphanumeric()) {
                    return 400;
                }
                rank = 300;
            }
        }
    }
    if rank != 0 {
        return rank;
    }
    let fuzzy = if needle.is_ascii() {
        let mut bytes = name.bytes();
        needle.iter().all(|&c| bytes.any(|n| n == c))
    } else {
        let mut chars = name.chars();
        token.text.chars().all(|c| chars.any(|n| n == c))
    };
    if fuzzy {
        100
    } else {
        0
    }
}

fn search_index(index: &[IndexedFile], query: &str, limit: usize) -> Vec<FileSearchHit> {
    let query = query.to_lowercase();
    let mut tokens: Vec<_> = query
        .split_whitespace()
        .map(|text| Token {
            text,
            bits: mask(text),
            pairs: pair_mask(text),
            in_parent: false,
        })
        .collect();
    let required = tokens.iter().fold(0, |m, token| m | token.bits);
    let mut last_parent = std::ptr::null();
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let mut best = BinaryHeap::with_capacity(limit.min(index.len()));
    for (i, file) in index.iter().enumerate() {
        if (file.mask | file.parent.mask) & required != required {
            continue;
        }
        if last_parent != Arc::as_ptr(&file.parent) {
            last_parent = Arc::as_ptr(&file.parent);
            for token in &mut tokens {
                token.in_parent = file.parent.mask & token.bits == token.bits
                    && file.parent.folded.contains(token.text);
            }
        }
        let name = &file.text[file.name_len as usize..];
        let mut score = 600;
        if name != query {
            for token in &tokens {
                score = score.min(token_rank(name, file, token));
                if score == 0 {
                    break;
                }
            }
            if score == 0 {
                continue;
            }
            if tokens.len() > 1 && name.starts_with(&query) {
                score = 500;
            }
        }
        score += match now.saturating_sub(file.modified_secs) / 86_400 {
            0 => 8,
            1..=7 => 5,
            8..=30 => 2,
            _ => 0,
        };
        if file.is_dir && score < 500 {
            score -= 10;
        }
        let candidate = (score, file.modified_secs, Reverse(i));
        if best.len() < limit {
            best.push(Reverse(candidate));
        } else if best.peek().is_some_and(|worst| candidate > worst.0) {
            *best.peek_mut().unwrap() = Reverse(candidate);
        }
    }
    best.into_sorted_vec()
        .into_iter()
        .map(|Reverse((score, _, Reverse(i)))| index[i].hit(score))
        .collect()
}

fn with_action_path(path: &str, dispatch: impl FnOnce(&HSTRING) -> bool) -> bool {
    let Some(local) = checked_local(Path::new(path)) else {
        return false;
    };
    // Keep the target and every ancestor pinned until the shell call returns.
    dispatch(&HSTRING::from(local.path.as_os_str()))
}

pub fn open_file_or_folder(path: &str) -> bool {
    with_action_path(path, |path| unsafe {
        ShellExecuteW(
            HWND::default(),
            w!("open"),
            path,
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
        .0 as isize
            > 32
    })
}

pub fn reveal_in_explorer(path: &str) -> bool {
    with_action_path(path, |path| {
        with_shell_item(path, |item| unsafe {
            SHOpenFolderAndSelectItems(item, None, 0).is_ok()
        })
    })
}

fn with_shell_item(
    path: &HSTRING,
    select: impl FnOnce(*const windows::Win32::UI::Shell::Common::ITEMIDLIST) -> bool,
) -> bool {
    // The shell receives one absolute item ID, never a command line.
    unsafe {
        let initialized = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        let mut item = std::ptr::null_mut();
        let parsed = SHParseDisplayName(path, None, &mut item, 0, None).is_ok();
        let success = parsed && !item.is_null() && select(item);
        CoTaskMemFree(Some(item.cast()));
        if initialized {
            CoUninitialize();
        }
        success
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Storage::FileSystem::{SetFileAttributesW, FILE_ATTRIBUTE_NORMAL};

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let dir = std::env::temp_dir().join(format!(
                "chalz-file-search-{}-{}-{}",
                std::process::id(),
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap()
                    .as_nanos(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&dir).unwrap();
            Self(dir)
        }

        fn file(&self, relative: &str) -> PathBuf {
            let p = self.0.join(relative);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(&p, []).unwrap();
            p
        }

        fn service(&self) -> FileSearchService {
            let mut service = FileSearchService::with_extra_roots(vec![self.0.clone()]);
            service.standard_roots = false;
            service
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).unwrap();
        }
    }

    fn folder(path: &str) -> Arc<Directory> {
        Arc::new(Directory::new(Path::new(path), None))
    }

    fn sample(parent: &str, name: &str, modified: u64) -> IndexedFile {
        IndexedFile::new(folder(parent), name, false, modified)
    }

    #[test]
    fn ranks_exact_prefix_boundary_substring_path_then_fuzzy() {
        let files = [
            sample("Docs", "b_u_d_g_e_t.pdf", 5),
            sample("Budget", "other.pdf", 5),
            sample("Docs", "mybudget.csv", 5),
            sample("Docs", "my-Budget.xlsx", 5),
            sample("Docs", "Budget.PDF", 5),
            sample("Docs", "BUDGET", 5),
        ];
        let hits = search_index(&files, "BudGet", 10);
        assert_eq!(
            hits.iter().map(|h| h.name.as_str()).collect::<Vec<_>>(),
            [
                "BUDGET",
                "Budget.PDF",
                "my-Budget.xlsx",
                "mybudget.csv",
                "other.pdf",
                "b_u_d_g_e_t.pdf"
            ]
        );
        assert!(hits.windows(2).all(|w| w[0].score > w[1].score));
        assert_eq!(hits[1].ext, "pdf");
        assert_eq!(search_index(&files, "budget", 2), hits[..2]);
    }

    #[test]
    fn unicode_case_fuzzy_and_later_word_boundaries_survive_prefiltering() {
        let files = [
            sample("Docs", "résumé.pdf", 1),
            sample("Docs", "État-Été.csv", 1),
            sample("Docs", "abcété-été.txt", 1),
            sample("Docs", "abcété.csv", 1),
        ];
        let results = search_index(&files, "ÉTÉ", 8);
        assert_eq!(results.len(), 3);
        assert_eq!(results[0].score, results[1].score);
        assert!(results[1].score > results[2].score);
        assert_eq!(search_index(&files, "RÉM", 8)[0].name, "résumé.pdf");
    }

    #[test]
    fn tokens_match_across_name_and_parent_and_require_every_word() {
        let files = [
            sample("2026", "Budget.XLSX", 1),
            sample("Docs", "budget 2026", 1),
            sample("Docs", "budget-2026.csv", 1),
            sample("Docs", "budget-2025.csv", 1),
        ];
        let hits = search_index(&files, "budget 2026", 10);
        assert_eq!(hits.len(), 3);
        assert_eq!(hits[0].name, "budget 2026");
        assert_eq!(hits[1].name, "budget-2026.csv");
        assert_eq!(hits[2].parent_display, "2026");
        assert_eq!(search_index(&files, "2026   budget", 10).len(), 3);
    }

    #[test]
    fn ranks_newer_files_and_breaks_equal_ties_by_path() {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs();
        let mut files = [
            sample("Z", "tax.csv", now),
            sample("B", "tax.csv", 1),
            sample("A", "tax.csv", 1),
            IndexedFile::new(folder("M"), "old-tax.csv", true, now),
            sample("M", "old-tax.csv", 1),
        ];
        sort_index(&mut files);
        let hits = search_index(&files, "tax", 10);
        assert_eq!(hits[0].parent_display, "Z");
        assert!(hits[0].score > hits[1].score);
        assert_eq!(hits[1].parent_display, "A");
        assert_eq!(hits[2].parent_display, "B");
        assert!(!hits[3].is_dir);
        assert!(hits[4].is_dir && hits[4].ext.is_empty());
    }

    #[test]
    fn skips_noise_hidden_system_and_too_deep_entries() {
        let dir = TempDir::new();
        for name in [
            "node_modules",
            ".GIT",
            "target",
            "dist",
            "build",
            "__pycache__",
            ".venv",
            "venv",
            ".cache",
            "AppData",
            "$RECYCLE.BIN",
            "System Volume Information",
            ".vs",
            ".idea",
            "obj",
            "bin",
        ] {
            dir.file(&format!("{name}/ignored.txt"));
        }
        let hidden = dir.file("hidden.txt");
        let system = dir.file("system.txt");
        dir.file("a/b/c/d/visible.txt");
        dir.file("a/b/c/d/e/too-deep.txt");
        unsafe {
            SetFileAttributesW(&HSTRING::from(hidden.as_os_str()), FILE_ATTRIBUTE_HIDDEN).unwrap();
            SetFileAttributesW(&HSTRING::from(system.as_os_str()), FILE_ATTRIBUTE_SYSTEM).unwrap();
        }
        let files = build_index(false, &[dir.0.clone(), dir.0.join("absent")], &|| false);
        unsafe {
            for p in [&hidden, &system] {
                SetFileAttributesW(&HSTRING::from(p.as_os_str()), FILE_ATTRIBUTE_NORMAL).unwrap();
            }
        }
        assert_eq!(
            files
                .iter()
                .filter(|f| !f.is_dir)
                .map(|f| f.name())
                .collect::<Vec<_>>(),
            ["visible.txt"]
        );
        assert_eq!(files.len(), MAX_DEPTH + 1);
    }

    #[test]
    fn bounds_and_deduplicates_roots_and_obeys_cancellation() {
        let dir = TempDir::new();
        for n in 0..8 {
            dir.file(&format!("inside/file{n}.txt"));
        }
        let paths = vec![dir.0.clone(), dir.0.join("."), dir.0.join("inside")];
        let files = build_index(false, &paths, &|| false);
        assert_eq!(files.len(), 9);
        assert!(build_index(false, &paths, &|| true).is_empty());
        let mut builder = Builder::new(&|| false);
        builder.limit = 4;
        builder.add_roots(paths.clone());
        assert_eq!(builder.files.len(), 4);
        let mut builder = Builder::new(&|| false);
        builder.bytes_left = 1;
        builder.add_roots(paths);
        assert!(builder.files.is_empty() && builder.full());
    }

    #[test]
    fn rejects_nonlocal_device_and_traversal_syntax_before_io() {
        for path in [
            r"\\offline\share",
            r"\\?\UNC\host\share",
            r"\\.\C:\temp",
            r"C:relative",
            r"C:\foo\..\bar",
            r"C:\folder\file:stream",
            r"relative",
            "C:\\abc\0def",
        ] {
            assert!(local_drive(Path::new(path)).is_none(), "{path}");
        }
        assert_eq!(local_drive(Path::new(r"C:\Docs")), Some(b'C'));
    }

    #[test]
    fn parent_labels_shorten_home_and_tolerate_short_or_non_unicode_paths() {
        let home = Path::new(r"C:\Users\Ada");
        assert_eq!(parent_display(home, Some(home)), "~");
        assert_eq!(
            parent_display(&home.join(r"Documents\Projects"), Some(home)),
            r"Documents\Projects"
        );
        assert_eq!(
            parent_display(&home.join("Downloads"), Some(home)),
            "Downloads"
        );
        assert_eq!(
            parent_display(Path::new(r"D:\Archives\Lab\Reports"), Some(home)),
            r"Lab\Reports"
        );
        assert_eq!(parent_display(Path::new("x"), None), "x");
        assert_eq!(parent_display(Path::new(r"D:\Work"), None), "Work");
        assert_eq!(parent_display(Path::new(r"D:\"), None), r"D:\");
        assert_eq!(parent_display(Path::new(""), None), "");
        let invalid = OsString::from_wide(&[0xd800]);
        assert_eq!(parent_display(&home.join(invalid), Some(home)), "\u{fffd}");
    }

    fn wait_for_scan(service: &FileSearchService) {
        let start = Instant::now();
        while service.is_indexing() {
            assert!(
                start.elapsed() < Duration::from_secs(10),
                "indexer timed out"
            );
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    #[test]
    fn lazy_service_publishes_refreshes_and_evicts() {
        let dir = TempDir::new();
        let path = dir.file("Budget-2026.PDF");
        let service = dir.service();
        for q in ["", "  ", " x ", " é "] {
            assert!(service.search(q, 10).is_empty());
        }
        assert!(service.search("budget", 0).is_empty());
        assert_eq!(service.index_version(), 0);
        assert!(!service.is_indexing());
        assert!(service.shared.state.lock().unwrap().index.is_empty());
        service.ensure_warm();
        service.ensure_warm();
        wait_for_scan(&service);
        assert_eq!(service.index_version(), 1);
        let hits = service.search(" BUDGET ", 10);
        assert_eq!(hits.len(), 1);
        assert_eq!(Path::new(&hits[0].path), path);
        dir.file("new.txt");
        service.ensure_warm();
        assert!(!service.is_indexing());
        assert_eq!(service.index_version(), 1);
        service.shared.state.lock().unwrap().updated = Some(Instant::now() - TTL);
        service.ensure_warm();
        wait_for_scan(&service);
        assert_eq!(service.index_version(), 2);
        assert_eq!(service.search("new", 10).len(), 1);
        service.release_idle();
        assert_eq!(service.index_version(), 3);
        assert!(service.shared.state.lock().unwrap().index.is_empty());
        assert!(service.search("new", 10).is_empty());
        wait_for_scan(&service);
        assert_eq!(service.index_version(), 4);
    }

    #[test]
    fn evicted_worker_cannot_republish_its_snapshot() {
        let dir = TempDir::new();
        dir.file("example.txt");
        let service = dir.service();
        service.ensure_warm();
        service.release_idle();
        let version = service.index_version();
        let start = Instant::now();
        while Arc::strong_count(&service.shared) != 1 {
            assert!(start.elapsed() < Duration::from_secs(10));
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(service.index_version(), version);
        assert!(!service.is_indexing());
        assert!(service.shared.state.lock().unwrap().index.is_empty());
    }

    #[test]
    fn empty_scan_has_a_ttl_and_drop_invalidates_the_generation() {
        let dir = TempDir::new();
        let service = dir.service();
        assert!(service.search("anything", 5).is_empty());
        wait_for_scan(&service);
        assert_eq!(service.index_version(), 1);
        assert!(service.search("anything", 5).is_empty());
        assert!(!service.is_indexing());
        let shared = service.shared.clone();
        let before = shared.generation.load(Ordering::Relaxed);
        drop(service);
        assert_ne!(shared.generation.load(Ordering::Relaxed), before);
    }

    #[test]
    fn shell_item_keeps_spaces_and_commas_and_rejects_injection_or_missing_files() {
        let dir = TempDir::new();
        let file = dir.file("two words, notes & data.txt");
        let raw = file.to_str().unwrap();
        assert!(with_action_path(raw, |path| path.to_string_lossy() == raw));
        assert!(!reveal_in_explorer(&format!("{raw}\",/select,\"other")));
        assert!(!reveal_in_explorer(&format!("{raw}\0.txt")));
        assert!(!open_file_or_folder(
            dir.0.join("missing").to_str().unwrap()
        ));
    }

    #[test]
    fn shell_dispatch_keeps_target_and_ancestors_pinned_until_return() {
        let dir = TempDir::new();
        let file = dir.file("folder/report, notes.txt");
        let parent = file.parent().unwrap();
        let renamed = dir.0.join("renamed");
        assert!(with_action_path(file.to_str().unwrap(), |wide| {
            let path = PathBuf::from(wide.to_os_string());
            let _opened = File::options().read(true).write(true).open(&path).unwrap();
            with_shell_item(wide, |_| {
                assert_eq!(
                    fs::rename(&path, &renamed).unwrap_err().raw_os_error(),
                    Some(32)
                );
                assert_eq!(
                    fs::rename(parent, &renamed).unwrap_err().raw_os_error(),
                    Some(32)
                );
                true
            })
        }));
        fs::rename(&file, &renamed).unwrap();
        fs::rename(parent, dir.0.join("moved")).unwrap();
    }

    #[test]
    fn recent_shortcut_indexes_its_local_target_only_once() {
        let dir = TempDir::new();
        let file = dir.file("Docs/report.txt");
        let recent = dir.0.join("Recent");
        fs::create_dir(&recent).unwrap();
        let shortcut = recent.join("report.txt.lnk");
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap();
            {
                let link: IShellLinkW =
                    CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
                link.SetPath(&HSTRING::from(file.as_os_str())).unwrap();
                let persist: IPersistFile = link.cast().unwrap();
                persist
                    .Save(&HSTRING::from(shortcut.as_os_str()), true)
                    .unwrap();
            }
            let mut builder = Builder::new(&|| false);
            builder.add_recent(&recent);
            CoUninitialize();
            assert_eq!(builder.files.len(), 1);
            assert_eq!(builder.files[0].name(), "report.txt");
            builder.add_roots([dir.0.join("Docs")]);
            assert_eq!(builder.files.len(), 1);
        }
    }

    #[test]
    fn full_index_search_smoke() {
        let mut builder = Builder::new(&|| false);
        let dir = TempDir::new();
        let meta = fs::metadata(dir.file("data")).unwrap();
        for group in 0..120 {
            let parent = folder(&format!(r"C:\Documents\Projects\Group{group}"));
            for n in 0..100 {
                builder.add(&parent, &format!("Budget_{group:03}_{n:02}.PDF"), &meta);
            }
        }
        assert_eq!(builder.files.len(), MAX_ENTRIES);
        eprintln!(
            "Index budget charged: {} bytes",
            INDEX_BUDGET - builder.bytes_left
        );
        let rounds = if cfg!(debug_assertions) { 1 } else { 100 };
        for (q, count) in [
            ("zz", 0),
            ("budget", 8),
            ("dg", 8),
            ("bgt", 8),
            ("proj", 8),
            ("budget 015", 8),
        ] {
            let start = Instant::now();
            for _ in 0..rounds {
                assert_eq!(
                    std::hint::black_box(search_index(&builder.files, q, 8)).len(),
                    count
                );
            }
            eprintln!("{q:?}: {:?} per search", start.elapsed() / rounds);
        }
    }
}

//! Waits for a change to one file, or for a signal, without a timer.

use std::ffi::OsStr;
use std::fs::{File, OpenOptions};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};

use windows::core::PCWSTR;
use windows::Win32::Foundation::{ERROR_IO_INCOMPLETE, HANDLE, WAIT_FAILED};
use windows::Win32::Storage::FileSystem::{
    ReadDirectoryChangesW, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OVERLAPPED, FILE_LIST_DIRECTORY,
    FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE,
};
use windows::Win32::System::Threading::{CreateEventW, SetEvent, WaitForMultipleObjects, INFINITE};
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};

/// Wakes one waiting thread. A signal sent while nobody waits is kept.
pub struct Signal(OwnedHandle);

impl Signal {
    pub fn new() -> Self {
        Self(event(false).expect("create a wake event"))
    }

    pub fn set(&self) {
        let _ = unsafe { SetEvent(HANDLE(self.0.as_raw_handle())) };
    }
}

fn event(manual_reset: bool) -> windows::core::Result<OwnedHandle> {
    unsafe {
        let handle = CreateEventW(None, manual_reset, false, PCWSTR::null())?;
        Ok(OwnedHandle::from_raw_handle(handle.0))
    }
}

/// Sleeps until the signal is set or a watched folder reports something. False if waiting is
/// impossible.
pub fn wait<'a>(signal: &Signal, watches: impl Iterator<Item = &'a FileWatch>) -> bool {
    let mut handles = vec![HANDLE(signal.0.as_raw_handle())];
    handles.extend(watches.map(|w| HANDLE(w.done.as_raw_handle())));
    unsafe { WaitForMultipleObjects(&handles, false, INFINITE) != WAIT_FAILED }
}

/// Room for about 200 changes between two looks. Windows reports an overflow, so none is lost.
const BUFFER_WORDS: usize = 4096;

/// Written by Windows while a request is pending.
struct Request {
    overlapped: OVERLAPPED,
    buffer: [u32; BUFFER_WORDS],
}

/// Change notifications for one file, including its creation, replacement and deletion. Windows
/// only reports on whole folders, so other names are sorted out here without opening any file.
pub struct FileWatch {
    path: PathBuf,
    name: Vec<u16>,
    folder: File,
    done: OwnedHandle,
    /// From `Box::into_raw`, because Windows writes to it behind the compiler's back.
    request: *mut Request,
    pending: bool,
}

impl FileWatch {
    /// `None` when the folder does not exist or its file system sends no notifications.
    pub fn new(path: &Path) -> Option<Self> {
        let name = fold(path.file_name()?);
        let folder = OpenOptions::new()
            .access_mode(FILE_LIST_DIRECTORY.0)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0 | FILE_FLAG_OVERLAPPED.0)
            .open(path.parent()?)
            .ok()?;
        let done = event(true).ok()?;
        let request = Box::new(Request {
            overlapped: OVERLAPPED {
                hEvent: HANDLE(done.as_raw_handle()),
                ..Default::default()
            },
            buffer: [0; BUFFER_WORDS],
        });
        let mut watch = Self {
            path: path.to_path_buf(),
            name,
            folder,
            done,
            request: Box::into_raw(request),
            pending: false,
        };
        watch.listen();
        watch.pending.then_some(watch)
    }

    pub fn covers(&self, path: &Path) -> bool {
        self.path == path
    }

    /// False once the folder is gone. Such a watch must be dropped, not waited for.
    pub fn is_live(&self) -> bool {
        self.pending
    }

    /// Whether the file may have changed since the last call. Never blocks.
    pub fn changed(&mut self) -> bool {
        if !self.pending {
            return false;
        }
        let mut len = 0;
        let result = unsafe {
            GetOverlappedResult(self.handle(), &raw const (*self.request).overlapped, &mut len, false)
        };
        match result {
            Err(e) if e.code() == ERROR_IO_INCOMPLETE.to_hresult() => return false,
            Err(_) => {
                self.pending = false;
                return true;
            }
            Ok(()) => self.pending = false,
        }
        // Nothing is pending, so the buffer is ours until `listen`.
        let buffer = unsafe { &(*self.request).buffer };
        let bytes: Vec<u8> = buffer
            .iter()
            .take((len as usize).div_ceil(4))
            .flat_map(|word| word.to_le_bytes())
            .collect();
        // No entries at all means more changes than fit.
        let hit = len == 0 || names(&bytes).any(|name| fold_units(&name) == self.name);
        self.listen();
        hit || !self.pending
    }

    fn listen(&mut self) {
        let started = unsafe {
            ReadDirectoryChangesW(
                self.handle(),
                (&raw mut (*self.request).buffer).cast(),
                (BUFFER_WORDS * 4) as u32,
                false,
                FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_LAST_WRITE,
                None,
                Some(&raw mut (*self.request).overlapped),
                None,
            )
        };
        self.pending = started.is_ok();
    }

    fn handle(&self) -> HANDLE {
        HANDLE(self.folder.as_raw_handle())
    }
}

impl Drop for FileWatch {
    fn drop(&mut self) {
        unsafe {
            if self.pending {
                let overlapped = &raw const (*self.request).overlapped;
                let _ = CancelIoEx(self.handle(), Some(overlapped));
                // Windows may write to the request until the cancellation is through.
                let _ = GetOverlappedResult(self.handle(), overlapped, &mut 0, true);
            }
            drop(Box::from_raw(self.request));
        }
    }
}

fn fold(name: &OsStr) -> Vec<u16> {
    fold_units(&name.encode_wide().collect::<Vec<_>>())
}

fn fold_units(name: &[u16]) -> Vec<u16> {
    let ascii_lower = |&c: &u16| match u8::try_from(c) {
        Ok(b) => b.to_ascii_lowercase().into(),
        Err(_) => c,
    };
    name.iter().map(ascii_lower).collect()
}

/// File names in a chain of FILE_NOTIFY_INFORMATION entries: next offset, action, name length in
/// bytes, name.
fn names(bytes: &[u8]) -> impl Iterator<Item = Vec<u16>> + '_ {
    let word = |at: usize| {
        let word = bytes.get(at..at + 4)?;
        Some(u32::from_le_bytes(word.try_into().ok()?) as usize)
    };
    let mut at = Some(0);
    std::iter::from_fn(move || {
        let start = at?;
        let (next, len) = (word(start)?, word(start + 8)?);
        at = (next != 0).then_some(start + next);
        let name = bytes.get(start + 12..start + 12 + len)?;
        Some(name.as_chunks().0.iter().map(|&unit| u16::from_le_bytes(unit)).collect())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::thread;
    use std::time::{Duration, Instant};

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            let mut random = [0; 16];
            getrandom::getrandom(&mut random).unwrap();
            let name = format!("chalzdock-watch-{:032x}", u128::from_le_bytes(random));
            let dir = std::env::temp_dir().join(name);
            fs::create_dir(&dir).unwrap();
            Self(dir)
        }

        /// Succeeds only while nobody else has the folder open.
        fn open_exclusively(&self) -> std::io::Result<File> {
            OpenOptions::new()
                .access_mode(FILE_LIST_DIRECTORY.0)
                .share_mode(0)
                .custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0)
                .open(&self.0)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn changes_within(watch: &mut FileWatch, time: Duration) -> bool {
        let start = Instant::now();
        while start.elapsed() < time {
            if watch.changed() {
                return true;
            }
            thread::sleep(Duration::from_millis(5));
        }
        false
    }

    const SOON: Duration = Duration::from_secs(5);
    const QUIET: Duration = Duration::from_millis(150);

    #[test]
    fn every_way_to_change_the_file_is_reported() {
        let dir = TempDir::new();
        let file = dir.0.join("Auth.json");
        let mut watch = FileWatch::new(&dir.0.join("auth.JSON")).unwrap();
        let steps: [(&str, &dyn Fn()); 5] = [
            ("created", &|| fs::write(&file, "1").unwrap()),
            ("rewritten", &|| fs::write(&file, "22").unwrap()),
            ("replaced", &|| {
                fs::write(dir.0.join("tmp"), "3").unwrap();
                fs::rename(dir.0.join("tmp"), &file).unwrap();
            }),
            ("moved away", &|| fs::rename(&file, dir.0.join("old")).unwrap()),
            ("moved back and deleted", &|| {
                fs::rename(dir.0.join("old"), &file).unwrap();
                fs::remove_file(&file).unwrap();
            }),
        ];
        for (what, step) in steps {
            while changes_within(&mut watch, QUIET) {}
            step();
            assert!(changes_within(&mut watch, SOON), "{what}");
        }
        assert!(watch.is_live());
    }

    #[test]
    fn other_files_and_reading_the_file_are_not_changes() {
        let dir = TempDir::new();
        let file = dir.0.join("auth.json");
        fs::write(&file, "1").unwrap();
        let mut watch = FileWatch::new(&file).unwrap();
        fs::create_dir(dir.0.join("sub")).unwrap();
        for i in 0..50 {
            fs::write(dir.0.join("history.jsonl"), i.to_string()).unwrap();
            fs::write(dir.0.join("auth.json.tmp"), i.to_string()).unwrap();
            fs::write(dir.0.join("sub").join("auth.json"), i.to_string()).unwrap();
            fs::read(&file).unwrap();
            assert!(!watch.changed());
        }
        assert!(!changes_within(&mut watch, QUIET));
    }

    #[test]
    fn more_changes_than_fit_count_as_a_change() {
        let dir = TempDir::new();
        let mut watch = FileWatch::new(&dir.0.join("auth.json")).unwrap();
        for i in 0..400 {
            fs::write(dir.0.join(format!("{i:0>60}")), "").unwrap();
        }
        assert!(changes_within(&mut watch, SOON));
        assert!(watch.is_live());
    }

    #[test]
    fn a_removed_folder_ends_the_watch_and_a_missing_one_never_starts() {
        let dir = TempDir::new();
        let mut watch = FileWatch::new(&dir.0.join("auth.json")).unwrap();
        fs::remove_dir_all(&dir.0).unwrap();
        assert!(changes_within(&mut watch, SOON));
        assert!(!watch.is_live());
        assert!(!watch.changed());
        drop(watch);
        assert!(!dir.0.exists());
        assert!(FileWatch::new(&dir.0.join("auth.json")).is_none());
        assert!(FileWatch::new(Path::new("")).is_none());
    }

    #[test]
    fn dropping_a_watch_closes_its_folder() {
        let dir = TempDir::new();
        for i in 0..200 {
            let watch = FileWatch::new(&dir.0.join("auth.json")).unwrap();
            if i % 2 == 0 {
                // Something to report at the moment of the cancellation.
                fs::write(dir.0.join("auth.json"), "x").unwrap();
            }
            assert!(dir.open_exclusively().is_err());
            drop(watch);
        }
        dir.open_exclusively().unwrap();
    }

    #[test]
    fn waiting_ends_on_a_signal_or_a_change() {
        let dir = TempDir::new();
        let signal = Signal::new();
        signal.set();
        assert!(wait(&signal, std::iter::empty()));

        let watch = FileWatch::new(&dir.0.join("auth.json")).unwrap();
        thread::scope(|s| {
            s.spawn(|| {
                thread::sleep(Duration::from_millis(50));
                fs::write(dir.0.join("auth.json"), "x").unwrap();
            });
            assert!(wait(&signal, std::iter::once(&watch)));
        });
    }

    #[test]
    fn damaged_entries_end_the_list() {
        let entry = |next: u32, len: u32, name: &str| {
            let mut e: Vec<u8> = [next, 1, len].iter().flat_map(|w| w.to_le_bytes()).collect();
            e.extend(name.encode_utf16().flat_map(u16::to_le_bytes));
            e
        };
        let two = [entry(16, 4, "ab"), entry(0, 4, "cd")].concat();
        let found: Vec<_> = names(&two).map(|n| String::from_utf16(&n).unwrap()).collect();
        assert_eq!(found, ["ab", "cd"]);
        assert_eq!(names(&entry(0, 400, "ab")).count(), 0);
        assert_eq!(names(&entry(9999, 4, "ab")).count(), 1);
        assert_eq!(names(&[]).count(), 0);
    }
}

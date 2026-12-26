//! Windows' drives and the walk over one of them: the person's own folders on it first (Desktop, Documents, Downloads,
//! OneDrive, a whole stick), then what is near its top, then everything deep in it, which Windows lets work only when
//! nobody else wants the processor or the disk.
use std::collections::VecDeque;
use std::ffi::{OsString, c_void};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::thread::JoinHandle;

use windows_sys::Win32::Foundation::{ERROR_NO_MORE_FILES, ERROR_OPERATION_ABORTED, FILETIME, GetLastError, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_OFFLINE, FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS, FILE_ATTRIBUTE_RECALL_ON_OPEN, FILE_ATTRIBUTE_REPARSE_POINT, FIND_FIRST_EX_LARGE_FETCH, FindClose, FindExInfoBasic, FindExSearchNameMatch,
    FindFirstFileExW, FindNextFileW, GetDriveTypeW, GetFileAttributesW, GetLogicalDrives, GetVolumeInformationW, INVALID_FILE_ATTRIBUTES, WIN32_FIND_DATAW,
};
use windows_sys::Win32::System::Com::CoTaskMemFree;
use windows_sys::Win32::System::Diagnostics::Debug::{SEM_FAILCRITICALERRORS, SEM_NOOPENFILEERRORBOX, SetThreadErrorMode};
use windows_sys::Win32::System::IO::CancelSynchronousIo;
use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_MODE_BACKGROUND_BEGIN, THREAD_MODE_BACKGROUND_END, THREAD_PRIORITY_BELOW_NORMAL};
use windows_sys::Win32::System::WindowsProgramming::{DRIVE_FIXED, DRIVE_REMOVABLE};
use windows_sys::Win32::UI::Shell::{FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_PublicDesktop, FOLDERID_PublicDocuments, FOLDERID_PublicDownloads, SHGetKnownFolderPath};

use super::{Drive, Walk, is_likely, is_programs, lock};

/// Folders at the top of a drive that are Windows' or the programs'.
const TOP: [&str; 11] = ["windows", "windows.old", "program files", "program files (x86)", "programdata", "recovery", "perflogs", "msocache", "config.msi", "system volume information", "documents and settings"];

/// A path with `\\?\` before it (longer than 260 letters is all right then) and `\` after it.
type Dir = Vec<u16>;
/// The folders still to be read, those nearest to where a person looks first: Desktop is 0, a folder in it 1 (and any folder
/// called "Songs"), `C:\` itself `REST`, a folder at the top of it one more. Deeper than `NEAR` they are read as they come, the last found first:
/// otherwise all the folders of a drive would be waiting here at once.
const REST: usize = 2;
const NEAR: usize = 5;
#[derive(Default)]
pub(super) struct Left {
    near: [VecDeque<Dir>; NEAR + 1],
    deep: Vec<Dir>,
    /// the folders the walk began with: met again on the way, they are not read twice
    roots: Vec<Dir>,
}
impl Left {
    fn next(&mut self) -> Option<(Dir, usize)> {
        self.near.iter_mut().enumerate().find_map(|(far, q)| q.pop_front().map(|d| (d, far))).or_else(|| self.deep.pop().map(|d| (d, NEAR + 1)))
    }
    fn put(&mut self, d: Dir, far: usize) {
        match self.near.get_mut(far) {
            Some(q) => q.push_back(d),
            None => self.deep.push(d),
        }
    }
    fn root(&mut self, p: &Path, far: usize) {
        let w = wide(p);
        if !self.roots.iter().any(|r| same(r, &w)) {
            self.roots.push(w.clone());
            self.put(w, far);
        }
    }
}

fn wide(p: &Path) -> Dir {
    let p: Vec<u16> = p.as_os_str().encode_wide().map(|c| if c == b'/' as u16 { b'\\' as u16 } else { c }).collect();
    let mut w: Vec<u16> = if p.starts_with(&[b'\\' as u16; 2]) { Vec::new() } else { r"\\?\".encode_utf16().collect() };
    w.extend(p);
    if w.last() != Some(&(b'\\' as u16)) {
        w.push(b'\\' as u16);
    }
    w
}
fn plain(w: &[u16]) -> PathBuf {
    PathBuf::from(OsString::from_wide(w.strip_prefix(&[92, 92, 63, 92]).unwrap_or(w)))
}
fn same(a: &[u16], b: &[u16]) -> bool {
    let low = |c: u16| if (65..=90).contains(&c) { c + 32 } else { c };
    a.len() == b.len() && a.iter().zip(b).all(|(&x, &y)| low(x) == low(y))
}
fn is(name: &[u16], s: &str) -> bool {
    name.len() == s.len() && name.iter().zip(s.bytes()).all(|(&c, b)| c < 128 && (c as u8).eq_ignore_ascii_case(&b))
}

/// The windows Windows would open for a drive with nothing in it, not opened while this lives.
struct Quietly(u32);
impl Quietly {
    fn new() -> Quietly {
        let mut old = 0;
        unsafe { SetThreadErrorMode(SEM_FAILCRITICALERRORS | SEM_NOOPENFILEERRORBOX, &mut old) };
        Quietly(old)
    }
}
impl Drop for Quietly {
    fn drop(&mut self) {
        unsafe { SetThreadErrorMode(self.0, std::ptr::null_mut()) };
    }
}

pub(super) fn is_there(p: &Path) -> bool {
    let _q = Quietly::new();
    let mut w = wide(p);
    // (without the last `\`)
    if let Some(l) = w.last_mut() {
        *l = 0;
    }
    unsafe { GetFileAttributesW(w.as_ptr()) != INVALID_FILE_ATTRIBUTES }
}

/// The disks in the computer and those put into it. A card reader without a card, a CD, the network's drives and one made
/// of memory are left out.
pub(super) fn drives() -> Vec<Drive> {
    let _q = Quietly::new();
    let bits = unsafe { GetLogicalDrives() };
    let own = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
    let mut out = Vec::new();
    for i in (0..26).filter(|i| bits & (1 << i) != 0) {
        let letter = format!("{}:", (b'A' + i as u8) as char);
        let root: Vec<u16> = format!("{letter}\\").encode_utf16().chain([0]).collect();
        if ![DRIVE_FIXED, DRIVE_REMOVABLE].contains(&unsafe { GetDriveTypeW(root.as_ptr()) }) {
            continue;
        }
        let (mut name, mut number) = ([0u16; 64], 0u32);
        let ok = unsafe { GetVolumeInformationW(root.as_ptr(), name.as_mut_ptr(), name.len() as u32, &mut number, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), 0) };
        if ok == 0 {
            continue;
        }
        let name = String::from_utf16_lossy(&name[..name.iter().position(|&c| c == 0).unwrap_or(name.len())]).trim().to_string();
        let label = if letter.eq_ignore_ascii_case(&own) {
            String::new()
        } else if name.is_empty() {
            letter.clone()
        } else {
            format!("{letter} · {name}")
        };
        out.push(Drive { id: format!("{letter} {number:08X}"), root: PathBuf::from(format!("{letter}\\")), label, cloud: name.starts_with("Google Drive") });
    }
    out
}

/// Desktop, Documents, Downloads, wherever they were moved to, and OneDrive's folders.
fn own() -> Vec<PathBuf> {
    let mut out = Vec::new();
    for id in [&FOLDERID_Desktop, &FOLDERID_Documents, &FOLDERID_Downloads, &FOLDERID_PublicDesktop, &FOLDERID_PublicDocuments, &FOLDERID_PublicDownloads] {
        let mut p: *mut u16 = std::ptr::null_mut();
        unsafe {
            if SHGetKnownFolderPath(id, 0, std::ptr::null_mut(), &mut p) >= 0 && !p.is_null() {
                let n = (0..).take_while(|&i| *p.add(i) != 0).count();
                out.push(PathBuf::from(OsString::from_wide(std::slice::from_raw_parts(p, n))));
            }
            CoTaskMemFree(p as *const c_void);
        }
    }
    out.extend(["OneDrive", "OneDriveCommercial", "OneDriveConsumer"].iter().filter_map(std::env::var_os).filter(|p| !p.is_empty()).map(PathBuf::from));
    out
}

/// What chat and mail programs keep of the files sent to a person is under AppData: only that of it is read.
fn sent(local: &Path) -> Vec<PathBuf> {
    let mut out = vec![local.join(r"Microsoft\Windows\INetCache\Content.Outlook"), local.join(r"Microsoft\Olk\Attachments")];
    for p in std::fs::read_dir(local.join("Packages")).into_iter().flatten().flatten() {
        let name = p.file_name().to_string_lossy().to_ascii_lowercase();
        if ["whatsapp", "telegram"].iter().any(|n| name.contains(n)) {
            out.push(p.path().join("LocalState"));
        }
    }
    out.retain(|p| p.is_dir());
    out
}

/// Where the walk of a drive begins. `made_up`: a folder taken for one.
pub(super) fn start(d: &Drive, made_up: bool) -> Left {
    let _q = Quietly::new();
    let mut l = Left::default();
    if !made_up {
        let on = |p: &PathBuf| p.starts_with(&d.root);
        own().iter().filter(|p| on(p)).for_each(|p| l.root(p, 0));
        if let Some(p) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).filter(on) {
            sent(&p).iter().for_each(|p| l.root(p, 0));
        }
        if let Some(p) = std::env::var_os("USERPROFILE").map(PathBuf::from).filter(on) {
            l.root(&p, 1);
        }
    }
    l.root(&d.root, if made_up { 0 } else { REST });
    l
}

/// Goes over the folders that are left, one after the other, until there are none.
pub(super) fn walk(w: &Walk) {
    let _q = Quietly::new();
    let me = unsafe { GetCurrentThread() };
    unsafe { SetThreadPriority(me, THREAD_PRIORITY_BELOW_NORMAL) };
    let mut low = false;
    loop {
        let Some((dir, far)) = lock(&w.left).next() else { return };
        if (far > NEAR) != low {
            low = far > NEAR;
            unsafe { SetThreadPriority(me, if low { THREAD_MODE_BACKGROUND_BEGIN } else { THREAD_MODE_BACKGROUND_END }) };
        }
        let began = w.begin(plain(&dir));
        let (mut sub, mut files): (Vec<(Dir, bool)>, u64) = (Vec::new(), 0);
        let e = read(&dir, &mut |d, name| {
            files += 1;
            one(w, &dir, d, name, &mut sub)
        });
        // (another thread went on without this one)
        if !w.end(began, files) {
            return;
        }
        if e == ERROR_OPERATION_ABORTED {
            lock(&w.unread).push(plain(&dir));
        }
        let mut l = lock(&w.left);
        sub.retain(|p| !l.roots.iter().any(|r| same(r, &p.0)));
        // (back to front where the last is read first)
        if far + 1 > NEAR {
            sub.reverse();
        }
        sub.into_iter().for_each(|(d, likely)| l.put(d, if likely { 1 } else { far + 1 }));
    }
}
/// A read that does not end is given up by Windows (its thread goes on with the next folder).
pub(super) fn stop(h: &JoinHandle<()>) {
    unsafe { CancelSynchronousIo(h.as_raw_handle()) };
}

/// Every file and folder in one folder; the error that ended it (0: none).
fn read(dir: &[u16], each: &mut dyn FnMut(&WIN32_FIND_DATAW, &[u16])) -> u32 {
    let mut all = Vec::with_capacity(dir.len() + 2);
    all.extend_from_slice(dir);
    all.extend([b'*' as u16, 0]);
    unsafe {
        let mut d: WIN32_FIND_DATAW = std::mem::zeroed();
        let h = FindFirstFileExW(all.as_ptr(), FindExInfoBasic, &mut d as *mut _ as *mut c_void, FindExSearchNameMatch, std::ptr::null(), FIND_FIRST_EX_LARGE_FETCH);
        if h == INVALID_HANDLE_VALUE {
            return GetLastError();
        }
        let e = loop {
            let n = d.cFileName.iter().position(|&c| c == 0).unwrap_or(d.cFileName.len());
            each(&d, &d.cFileName[..n]);
            if FindNextFileW(h, &mut d) == 0 {
                break GetLastError();
            }
        };
        FindClose(h);
        if e == ERROR_NO_MORE_FILES { 0 } else { e }
    }
}

/// ms since 1970
fn time(t: FILETIME) -> u64 {
    ((((t.dwHighDateTime as u64) << 32) | t.dwLowDateTime as u64) / 10_000).saturating_sub(11_644_473_600_000)
}

/// One entry of a folder: a presentation is put in the list, a folder with those to read.
fn one(w: &Walk, dir: &[u16], d: &WIN32_FIND_DATAW, name: &[u16], sub: &mut Vec<(Dir, bool)>) {
    let has = |a: u32| d.dwFileAttributes & a != 0;
    if has(FILE_ATTRIBUTE_DIRECTORY) {
        // (a link to another folder, a junction: what it leads to is read where it is. OneDrive's folders are marked too,
        // with another mark)
        if is(name, ".") || is(name, "..") || (has(FILE_ATTRIBUTE_REPARSE_POINT) && d.dwReserved0 & 0x2000_0000 != 0) {
            return;
        }
        // `\\?\C:\`
        let top = dir.len() == 7;
        let s = String::from_utf16_lossy(name);
        // (found.000: what Windows saved of a broken disk)
        if is_programs(&s) || is(name, "AppData") || (top && (TOP.iter().any(|t| is(name, t)) || s.to_ascii_lowercase().starts_with("found.0"))) {
            return;
        }
        let mut p = Vec::with_capacity(dir.len() + name.len() + 1);
        p.extend_from_slice(dir);
        p.extend_from_slice(name);
        p.push(b'\\' as u16);
        sub.push((p, is_likely(&s)));
        return;
    }
    // (looked at by its last letters before anything is made of it: nearly every file is something else)
    let Some(dot) = name.iter().rposition(|&c| c == b'.' as u16) else { return };
    if super::KINDS.iter().any(|k| is(&name[dot + 1..], k)) {
        let size = ((d.nFileSizeHigh as u64) << 32) | d.nFileSizeLow as u64;
        let online = has(FILE_ATTRIBUTE_OFFLINE | FILE_ATTRIBUTE_RECALL_ON_OPEN | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS);
        w.file(plain(&[dir, name].concat()), time(d.ftLastWriteTime), size, online);
    }
}

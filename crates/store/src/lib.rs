//! Where PrismGuard keeps what it recorded, in `%LOCALAPPDATA%\PrismGuard`: one file per kind of record
//! and day, every record sealed on its own with AES-256-GCM (Windows' own BCrypt), so that file paths,
//! server names and program names are never on disk in the clear. The key is made once and kept
//! wrapped by DPAPI under the signed-in Windows user: another user, or the disk read on another
//! computer, can't open it. A program running as the same user can (it can ask DPAPI too).
#![cfg(windows)]

use pg_core::{Event, Settings, Shelf, civil_from_days, days_from_civil};
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use windows_sys::Win32::Foundation::{LocalFree, SYSTEMTIME};
use windows_sys::Win32::Security::Cryptography::*;
use windows_sys::Win32::Storage::FileSystem::{MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW};
use windows_sys::Win32::System::Time::SystemTimeToTzSpecificLocalTime;

const TAG: usize = 16;
const NONCE: usize = 12;
/// Mixed into DPAPI, so that the wrapped key is useless to a program that simply unwraps everything it finds
const ENTROPY: &[u8] = b"PrismGuard data key v1";

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

fn err(what: &str, status: impl std::fmt::Display) -> io::Error {
    io::Error::other(format!("{what}: {status}"))
}

pub fn random(n: usize) -> Vec<u8> {
    let mut v = vec![0u8; n];
    // SAFETY: the buffer is n bytes long
    let s = unsafe { BCryptGenRandom(std::ptr::null_mut(), v.as_mut_ptr(), n as u32, BCRYPT_USE_SYSTEM_PREFERRED_RNG) };
    assert!(s >= 0, "BCryptGenRandom failed: {s:#x}");
    v
}

fn dpapi(data: &[u8], protect: bool) -> io::Result<Vec<u8>> {
    let input = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 };
    let entropy = CRYPT_INTEGER_BLOB { cbData: ENTROPY.len() as u32, pbData: ENTROPY.as_ptr() as *mut u8 };
    let mut out = CRYPT_INTEGER_BLOB { cbData: 0, pbData: std::ptr::null_mut() };
    // SAFETY: all blobs point at live buffers; the output is freed with LocalFree as documented
    unsafe {
        let ok = if protect {
            CryptProtectData(&input, std::ptr::null(), &entropy, std::ptr::null(), std::ptr::null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out)
        } else {
            CryptUnprotectData(&input, std::ptr::null_mut(), &entropy, std::ptr::null(), std::ptr::null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out)
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        let v = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        LocalFree(out.pbData as _);
        Ok(v)
    }
}

/// The 32 bytes of the data key, wiped when dropped
struct Key([u8; 32]);

impl Drop for Key {
    fn drop(&mut self) {
        for b in self.0.iter_mut() {
            // SAFETY: a plain write to our own memory; volatile so that it isn't optimised away
            unsafe { std::ptr::write_volatile(b, 0) };
        }
    }
}

/// An AES-GCM key handle for the length of one job
struct Gcm {
    alg: BCRYPT_ALG_HANDLE,
    key: BCRYPT_KEY_HANDLE,
}

impl Gcm {
    fn new(k: &Key) -> io::Result<Gcm> {
        let mut alg = std::ptr::null_mut();
        let mut key = std::ptr::null_mut();
        // SAFETY: documented calls with live buffers; the handles are released in Drop
        unsafe {
            let s = BCryptOpenAlgorithmProvider(&mut alg, BCRYPT_AES_ALGORITHM, std::ptr::null(), 0);
            if s < 0 {
                return Err(err("BCryptOpenAlgorithmProvider", format!("{s:#x}")));
            }
            let g = Gcm { alg, key };
            let mode = wide("ChainingModeGCM");
            let s = BCryptSetProperty(g.alg, BCRYPT_CHAINING_MODE, mode.as_ptr() as *const u8, (mode.len() * 2) as u32, 0);
            if s < 0 {
                return Err(err("BCryptSetProperty", format!("{s:#x}")));
            }
            let s = BCryptGenerateSymmetricKey(g.alg, &mut key, std::ptr::null_mut(), 0, k.0.as_ptr(), 32, 0);
            if s < 0 {
                return Err(err("BCryptGenerateSymmetricKey", format!("{s:#x}")));
            }
            Ok(Gcm { key, ..g })
        }
    }

    fn info(nonce: &[u8], aad: &[u8], tag: &mut [u8; TAG]) -> BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO {
        // SAFETY: a plain C struct for which all zeroes is valid
        let mut i: BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO = unsafe { std::mem::zeroed() };
        i.cbSize = std::mem::size_of::<BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO>() as u32;
        i.dwInfoVersion = BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO_VERSION;
        i.pbNonce = nonce.as_ptr() as *mut u8;
        i.cbNonce = nonce.len() as u32;
        i.pbAuthData = aad.as_ptr() as *mut u8;
        i.cbAuthData = aad.len() as u32;
        i.pbTag = tag.as_mut_ptr();
        i.cbTag = TAG as u32;
        i
    }

    /// nonce | ciphertext | tag
    fn seal(&self, plain: &[u8], aad: &[u8]) -> Vec<u8> {
        let nonce = random(NONCE);
        let mut tag = [0u8; TAG];
        let info = Gcm::info(&nonce, aad, &mut tag);
        let mut out = vec![0u8; plain.len()];
        let mut n = 0u32;
        // SAFETY: input and output are plain.len() bytes; info points at live buffers
        let s = unsafe { BCryptEncrypt(self.key, plain.as_ptr(), plain.len() as u32, &info as *const _ as _, std::ptr::null_mut(), 0, out.as_mut_ptr(), out.len() as u32, &mut n, 0) };
        assert!(s >= 0, "BCryptEncrypt failed: {s:#x}");
        let mut v = nonce;
        v.extend(out);
        v.extend(tag);
        v
    }

    fn open(&self, sealed: &[u8], aad: &[u8]) -> Option<Vec<u8>> {
        if sealed.len() < NONCE + TAG {
            return None;
        }
        let (nonce, rest) = sealed.split_at(NONCE);
        let (ct, t) = rest.split_at(rest.len() - TAG);
        let mut tag: [u8; TAG] = t.try_into().ok()?;
        let info = Gcm::info(nonce, aad, &mut tag);
        let mut out = vec![0u8; ct.len()];
        let mut n = 0u32;
        // SAFETY: as in seal
        let s = unsafe { BCryptDecrypt(self.key, ct.as_ptr(), ct.len() as u32, &info as *const _ as _, std::ptr::null_mut(), 0, out.as_mut_ptr(), out.len() as u32, &mut n, 0) };
        (s >= 0).then_some(out)
    }
}

impl Drop for Gcm {
    fn drop(&mut self) {
        // SAFETY: handles made in new; null ones are skipped
        unsafe {
            if !self.key.is_null() {
                BCryptDestroyKey(self.key);
            }
            if !self.alg.is_null() {
                BCryptCloseAlgorithmProvider(self.alg, 0);
            }
        }
    }
}

/// Moves `from` onto `to`; with `replace` false it fails if `to` is already there
fn rename(from: &Path, to: &Path, replace: bool) -> io::Result<()> {
    let (f, t) = (wide(&from.to_string_lossy()), wide(&to.to_string_lossy()));
    let flags = MOVEFILE_WRITE_THROUGH | if replace { MOVEFILE_REPLACE_EXISTING } else { 0 };
    // SAFETY: two NUL-terminated paths
    if unsafe { MoveFileExW(f.as_ptr(), t.as_ptr(), flags) } == 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
}

/// One record on disk: "PG", version 1, 0, then the length of what follows and nonce | ciphertext | tag
const MAGIC: [u8; 4] = [b'P', b'G', 1, 0];

pub struct Store {
    dir: PathBuf,
    key: Key,
    /// Appends from the threads of one process go one at a time
    lock: Mutex<()>,
}

/// `PRISMGUARD_DATA` if set (the tests use it to stay away from the real records), otherwise `%LOCALAPPDATA%\PrismGuard`
pub fn data_dir() -> PathBuf {
    match std::env::var_os("PRISMGUARD_DATA") {
        Some(d) if !d.is_empty() => PathBuf::from(d),
        _ => PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join("PrismGuard"),
    }
}

impl Store {
    pub fn open() -> io::Result<Store> {
        Store::open_at(&data_dir())
    }

    /// Makes the folder and the key the first time
    pub fn open_at(dir: &Path) -> io::Result<Store> {
        fs::create_dir_all(dir)?;
        let path = dir.join("key.bin");
        let wrapped = match fs::read(&path) {
            Ok(w) => w,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                let w = dpapi(&random(32), true)?;
                let tmp = dir.join(format!("key.{}.tmp", std::process::id()));
                fs::write(&tmp, &w)?;
                // Another PrismGuard program may have made the key at the same moment: then use that one
                let r = rename(&tmp, &path, false);
                let _ = fs::remove_file(&tmp);
                match r {
                    Ok(()) => w,
                    Err(_) => fs::read(&path)?,
                }
            }
            Err(e) => return Err(e),
        };
        let raw = dpapi(&wrapped, false)?;
        let key = Key(raw.as_slice().try_into().map_err(|_| err("key.bin", "wrong length"))?);
        Ok(Store { dir: dir.to_path_buf(), key, lock: Mutex::new(()) })
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Writes one record to the file of its kind and of the local day it happened
    pub fn append(&self, e: &Event) -> io::Result<()> {
        let name = Shelf::of(e.kind).file(local_day(e.at));
        let sealed = Gcm::new(&self.key)?.seal(&pg_core::encode(e), name.as_bytes());
        let mut rec = MAGIC.to_vec();
        rec.extend((sealed.len() as u32).to_le_bytes());
        rec.extend(sealed);
        let _g = self.lock.lock().unwrap_or_else(|p| p.into_inner());
        // One write per record on a file opened for appending, so that two processes can't interleave inside a record
        OpenOptions::new().append(true).create(true).open(self.dir.join(name))?.write_all(&rec)
    }

    /// The records of one kind and day; a damaged or cut-off record ends the file, one that doesn't open is skipped
    pub fn read(&self, shelf: Shelf, day: i64) -> Vec<Event> {
        self.read_from(shelf, day, 0).0
    }

    /// The records after byte `from` of a file, and where the next read should start: for following a file as it grows
    pub fn read_from(&self, shelf: Shelf, day: i64, from: u64) -> (Vec<Event>, u64) {
        self.read_part(shelf, day, from, u64::MAX)
    }

    /// The same, only as many whole records as fit into `max` bytes of the file (a busy day comes in pieces)
    pub fn read_part(&self, shelf: Shelf, day: i64, from: u64, max: u64) -> (Vec<Event>, u64) {
        let name = shelf.file(day);
        let Ok(mut f) = fs::File::open(self.dir.join(&name)) else { return (vec![], from) };
        let mut b = vec![];
        use std::io::{Read, Seek, SeekFrom};
        if f.seek(SeekFrom::Start(from)).is_err() || f.take(max).read_to_end(&mut b).is_err() {
            return (vec![], from);
        }
        let Ok(g) = Gcm::new(&self.key) else { return (vec![], from) };
        let mut out = vec![];
        let mut o = 0;
        while o + 8 <= b.len() && b[o..o + 4] == MAGIC {
            let n = u32::from_le_bytes(b[o + 4..o + 8].try_into().unwrap()) as usize;
            let Some(sealed) = b.get(o + 8..o + 8 + n) else { break };
            if let Some(e) = g.open(sealed, name.as_bytes()).and_then(|p| pg_core::decode(&p)) {
                out.push(e);
            }
            o += 8 + n;
        }
        (out, from + o as u64)
    }

    /// Every kind of record from day `from` to day `to`, both included, oldest first
    pub fn read_days(&self, from: i64, to: i64) -> Vec<Event> {
        let mut v: Vec<Event> = (from..=to).flat_map(|d| Shelf::ALL.into_iter().flat_map(move |s| self.read(s, d))).collect();
        v.sort_by_key(|e| e.at);
        v
    }

    /// Deletes the files whose time is up (a week for server names, 30 days for the rest) and returns their names.
    /// Deleting doesn't overwrite: until Windows reuses the space, the encrypted bytes can stay on the disk.
    pub fn prune(&self, today: i64) -> io::Result<Vec<String>> {
        let mut gone = vec![];
        for f in fs::read_dir(&self.dir)? {
            let name = f?.file_name().to_string_lossy().into_owned();
            if let Some((shelf, day)) = Shelf::parse(&name)
                && shelf.expired(day, today)
            {
                fs::remove_file(self.dir.join(&name))?;
                gone.push(name);
            }
        }
        gone.sort();
        Ok(gone)
    }

    /// Puts together the records of days that are over (pg_core::packed), once for each day's file; how many records
    /// fewer there are. Not in the first minutes of a day: what is still being counted belongs to the day before.
    pub fn pack(&self, now: u64) -> io::Result<usize> {
        let today = local_day(now);
        if local_hm(now) < (0, 10) {
            return Ok(0);
        }
        let was: Vec<String> = self.load_blob("packed").map(|b| String::from_utf8_lossy(&b).lines().map(String::from).collect()).unwrap_or_default();
        let mut done = vec![];
        let mut fewer = 0;
        for f in fs::read_dir(&self.dir)? {
            let name = f?.file_name().to_string_lossy().into_owned();
            let Some((shelf, day)) = Shelf::parse(&name).filter(|x| x.1 < today) else { continue };
            if !was.contains(&name) {
                fewer += self.pack_day(shelf, day)?;
            }
            done.push(name);
        }
        done.sort();
        if done != was {
            self.save_blob("packed", done.join("\n").as_bytes())?;
        }
        Ok(fewer)
    }

    fn pack_day(&self, shelf: Shelf, day: i64) -> io::Result<usize> {
        let name = shelf.file(day);
        let path = self.dir.join(&name);
        let _g = self.lock.lock().unwrap_or_else(|p| p.into_inner());
        let (v, end) = self.read_from(shelf, day, 0);
        // a file with a damaged end stays as it is
        if fs::metadata(&path)?.len() != end {
            return Ok(0);
        }
        let before = v.len();
        let v = pg_core::packed(v);
        if v.len() == before {
            return Ok(0);
        }
        let g = Gcm::new(&self.key)?;
        let mut b = Vec::with_capacity(end as usize);
        for e in &v {
            let sealed = g.seal(&pg_core::encode(e), name.as_bytes());
            b.extend(MAGIC);
            b.extend((sealed.len() as u32).to_le_bytes());
            b.extend(sealed);
        }
        let tmp = self.dir.join(format!("{name}.{}.tmp", std::process::id()));
        fs::write(&tmp, &b)?;
        // another PrismGuard program wrote to it meanwhile: another time
        if fs::metadata(&path)?.len() != end {
            let _ = fs::remove_file(&tmp);
            return Err(err(&name, "still being written"));
        }
        rename(&tmp, &path, true)?;
        Ok(before - v.len())
    }

    /// What the mask makes its made-up values from, made the first time
    pub fn mask_secret(&self) -> Vec<u8> {
        self.load_blob("mask-secret").filter(|s| s.len() == 32).unwrap_or_else(|| {
            let s = random(32);
            let _ = self.save_blob("mask-secret", &s);
            s
        })
    }

    /// Small things kept whole, such as the settings: sealed with the same key and replaced in one step
    pub fn save_blob(&self, name: &str, data: &[u8]) -> io::Result<()> {
        let file = format!("{name}.bin");
        let sealed = Gcm::new(&self.key)?.seal(data, file.as_bytes());
        let tmp = self.dir.join(format!("{name}.{}.tmp", std::process::id()));
        fs::write(&tmp, [&MAGIC[..], &sealed].concat())?;
        rename(&tmp, &self.dir.join(&file), true)
    }

    pub fn load_blob(&self, name: &str) -> Option<Vec<u8>> {
        let file = format!("{name}.bin");
        let b = fs::read(self.dir.join(&file)).ok()?;
        if b.get(..4)? != MAGIC {
            return None;
        }
        Gcm::new(&self.key).ok()?.open(&b[4..], file.as_bytes())
    }

    /// Settings as the window last saved them; never saved yet means everything off
    pub fn settings(&self) -> Settings {
        self.load_blob("settings").map(|b| Settings::from_text(&String::from_utf8_lossy(&b))).unwrap_or_default()
    }

    pub fn save_settings(&self, s: &Settings) -> io::Result<()> {
        self.save_blob("settings", s.to_text().as_bytes())
    }

    /// Deletes every record, the settings and the key
    pub fn wipe(self) -> io::Result<()> {
        for f in fs::read_dir(&self.dir)? {
            let p = f?.path();
            let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            if name.ends_with(".pgl") || name.ends_with(".bin") || name.ends_with(".tmp") {
                fs::remove_file(&p)?;
            }
        }
        Ok(())
    }
}

/// Seconds since 1970, UTC
pub fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// Seconds to add to UTC to get the local time at that moment (daylight saving included)
pub fn utc_offset(at: u64) -> i64 {
    let days = (at / 86_400) as i64;
    let (y, m, d) = civil_from_days(days);
    let rem = at % 86_400;
    let utc = SYSTEMTIME { wYear: y as u16, wMonth: m as u16, wDayOfWeek: 0, wDay: d as u16, wHour: (rem / 3600) as u16, wMinute: (rem % 3600 / 60) as u16, wSecond: (rem % 60) as u16, wMilliseconds: 0 };
    // SAFETY: plain structs; a null time zone means the current one
    let mut l: SYSTEMTIME = unsafe { std::mem::zeroed() };
    if unsafe { SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc, &mut l) } == 0 {
        return 0;
    }
    let local = days_from_civil(l.wYear as i64, l.wMonth as u32, l.wDay as u32) * 86_400 + l.wHour as i64 * 3600 + l.wMinute as i64 * 60 + l.wSecond as i64;
    local - at as i64
}

/// The local day number (days since 1970-01-01) of a moment
pub fn local_day(at: u64) -> i64 {
    (at as i64 + utc_offset(at)).div_euclid(86_400)
}

pub fn today() -> i64 {
    local_day(now())
}

/// Local hour and minute
pub fn local_hm(at: u64) -> (u32, u32) {
    let s = (at as i64 + utc_offset(at)).rem_euclid(86_400) as u32;
    (s / 3600, s % 3600 / 60)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pg_core::{Kind, Outcome};

    // A folder of its own under the temporary folder; made-up records only.
    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("pg-store-test-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        d
    }

    fn ev(at: u64, kind: Kind, target: &str) -> Event {
        Event { at, app: "示例聊天".into(), exe: r"C:\Program Files\Demo Chat\demo.exe".into(), kind, target: target.into(), outcome: Outcome::Seen, first: false, count: 1 }
    }

    #[test]
    fn records_are_sealed_and_come_back() {
        let d = temp("seal");
        let s = Store::open_at(&d).unwrap();
        let t = now();
        s.append(&ev(t, Kind::Lookup, "secret-name.example")).unwrap();
        s.append(&ev(t + 1, Kind::Clipboard, "示例记事本")).unwrap();
        let day = local_day(t);
        let back = s.read_days(day, local_day(t + 1));
        assert_eq!(back.len(), 2);
        assert_eq!(back[0].target, "secret-name.example");
        // nothing readable on disk: not the server name, not the path, not the program name
        for f in fs::read_dir(&d).unwrap() {
            let b = fs::read(f.unwrap().path()).unwrap();
            for needle in ["secret-name", "Demo Chat", "示例"] {
                assert!(!b.windows(needle.len()).any(|w| w == needle.as_bytes()), "{needle} found in clear");
            }
        }
        // a second opening finds the same key
        drop(s);
        let s = Store::open_at(&d).unwrap();
        assert_eq!(s.read(Shelf::Dns, day).len(), 1);
        // following a growing file
        let (v, at) = s.read_from(Shelf::Dns, day, 0);
        assert_eq!(v.len(), 1);
        assert!(s.read_from(Shelf::Dns, day, at).0.is_empty());
        s.append(&ev(t + 2, Kind::Lookup, "later.example")).unwrap();
        let (v, _) = s.read_from(Shelf::Dns, day, at);
        assert_eq!(v.iter().map(|e| e.target.as_str()).collect::<Vec<_>>(), ["later.example"]);
        s.wipe().unwrap();
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn days_that_are_over_get_smaller() {
        let d = temp("pack");
        let s = Store::open_at(&d).unwrap();
        // noon today and yesterday, whatever the time zone
        let noon = |back: u64| {
            let t = now() - back * 86_400;
            let (h, m) = local_hm(t);
            t - h as u64 * 3600 - m as u64 * 60 + 12 * 3600
        };
        let (y, t) = (noon(1), noon(0));
        for i in 0..50 {
            s.append(&ev(y + i * 60, Kind::Connect, "server.example")).unwrap();
            s.append(&ev(t + i * 60, Kind::Connect, "server.example")).unwrap();
        }
        s.append(&ev(y + 5, Kind::Lookup, "other.example")).unwrap();
        let (yday, tday) = (local_day(y), local_day(t));
        // in pieces, the same records
        let (mut all, mut at) = (vec![], 0);
        loop {
            let (v, next) = s.read_part(Shelf::Dns, yday, at, 1000);
            if next == at {
                break;
            }
            assert!(v.len() < 10);
            (at, _) = (next, all.extend(v));
        }
        assert_eq!(all, s.read(Shelf::Dns, yday));
        let size = fs::metadata(d.join(Shelf::Dns.file(yday))).unwrap().len();
        assert_eq!(s.pack(t).unwrap(), 49);
        let v = s.read(Shelf::Dns, yday);
        assert_eq!((v.len(), v.iter().map(|e| e.count).sum::<u32>()), (2, 51));
        assert!(fs::metadata(d.join(Shelf::Dns.file(yday))).unwrap().len() < size / 10);
        assert_eq!(s.read(Shelf::Dns, tday).len(), 50, "today stays as it is");
        assert_eq!(s.pack(t).unwrap(), 0, "once");
        s.append(&ev(y + 7, Kind::Lookup, "late.example")).unwrap();
        assert_eq!(s.read(Shelf::Dns, yday).len(), 3, "still a file to add to");
        assert!(!fs::read_dir(&d).unwrap().any(|f| f.unwrap().file_name().to_string_lossy().ends_with(".tmp")));
        s.wipe().unwrap();
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn a_record_moved_to_another_file_or_changed_does_not_open() {
        let d = temp("move");
        let s = Store::open_at(&d).unwrap();
        let t = now();
        s.append(&ev(t, Kind::Lookup, "a.example")).unwrap();
        let day = local_day(t);
        let (dns, log) = (d.join(Shelf::Dns.file(day)), d.join(Shelf::Log.file(day)));
        fs::copy(&dns, &log).unwrap();
        assert!(s.read(Shelf::Log, day).is_empty());
        let mut b = fs::read(&dns).unwrap();
        let last = b.len() - 1;
        b[last] ^= 1;
        fs::write(&dns, &b).unwrap();
        assert!(s.read(Shelf::Dns, day).is_empty());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn old_files_go() {
        let d = temp("prune");
        let s = Store::open_at(&d).unwrap();
        let today = days_from_civil(2026, 12, 25);
        for (shelf, back) in [(Shelf::Dns, 6), (Shelf::Dns, 7), (Shelf::Dns, 8), (Shelf::Log, 29), (Shelf::Log, 30), (Shelf::Run, 31)] {
            fs::write(d.join(shelf.file(today - back)), b"x").unwrap();
        }
        let gone = s.prune(today).unwrap();
        assert_eq!(gone, ["dns-2026-12-17.pgl", "dns-2026-12-18.pgl", "log-2026-11-25.pgl", "run-2026-11-24.pgl"]);
        assert!(d.join("dns-2026-12-19.pgl").exists() && d.join("log-2026-11-26.pgl").exists() && d.join("key.bin").exists());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn settings_are_sealed() {
        let d = temp("settings");
        let s = Store::open_at(&d).unwrap();
        assert_eq!(s.settings(), Settings::default());
        let mut set = Settings::default();
        set.app_mut(r"C:\Program Files\Demo Chat\demo.exe", "示例聊天").grants.push(r"d:\demo-folder".into());
        s.save_settings(&set).unwrap();
        assert_eq!(s.settings(), set);
        let b = fs::read(d.join("settings.bin")).unwrap();
        assert!(!b.windows(11).any(|w| w == b"demo-folder"));
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn local_time_is_sane() {
        let t = now();
        assert!(utc_offset(t).abs() <= 14 * 3600);
        let (h, m) = local_hm(t);
        assert!(h < 24 && m < 60);
    }
}

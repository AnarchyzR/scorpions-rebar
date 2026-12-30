//! Newer versions. When the program opens, it reads the newest release's list from the project's page on
//! GitHub, a small text file. If that names a newer version, the person is asked, and a Yes puts the new
//! program in this one's place and opens it.
//!
//! These programs run as administrator, so only what the project's key has signed is ever taken: neither a
//! spoiled download nor somebody in the project's GitHub account can put another program there. The
//! signed list is made by `secure-boot\make-update.ps1`.

#![allow(non_snake_case, clippy::upper_case_acronyms)]

use crate::t;
use crate::win::{BOOL, HANDLE, Open, wide};
use std::ffi::c_void;
use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};

/// Where people get it by hand.
pub const PAGE: &str = "github.com/Wallsy19/scorpions-rebar/releases";
const RELEASES: &str = "https://github.com/Wallsy19/scorpions-rebar/releases/";
const LIST: &str = "Scorpions-Rebar-Update.txt";
const HEAD: &str = "Scorpion's Rebar update 1";
/// The public half of the project's key, as on the Secure Boot stick.
pub const CERTIFICATE: &[u8] = include_bytes!("../../secure-boot/scorpions-rebar.cer");
/// No program of ours is anywhere near this big.
const BIGGEST: usize = 64 << 20;
/// How the new program is told that it takes this one's place: with this one's process number.
const AFTER: &str = "--updated=";

// Versions.

/// Three numbers, and the number of a test before that version: its tests are older than itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version([u32; 3], u32);

/// In place of a test's number: the version itself.
const FINISHED: u32 = u32::MAX;

impl Version {
    pub const fn new(numbers: [u32; 3]) -> Version {
        Version(numbers, FINISHED)
    }

    /// `1.9.0` or `1.9.1-test.2`, and nothing else.
    pub fn read(text: &str) -> Option<Version> {
        let number = |n: &str| if n.bytes().all(|b| b.is_ascii_digit()) { n.parse().ok() } else { None };
        let (text, test) = match text.split_once("-test.") {
            Some((text, n)) => (text, number(n).filter(|&n| n != FINISHED)?),
            None => (text, FINISHED),
        };
        let mut n = text.split('.').map(number);
        let v = Version([n.next()??, n.next()??, n.next()??], test);
        n.next().is_none().then_some(v)
    }

    /// This program's own.
    pub fn mine() -> Version {
        Version::read(env!("CARGO_PKG_VERSION")).expect("the version in Cargo.toml is one of ours")
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let [a, b, c] = self.0;
        write!(f, "{a}.{b}.{c}")?;
        if self.1 == FINISHED { Ok(()) } else { write!(f, "-test.{}", self.1) }
    }
}

// The signed list.

/// Which of the two programs this is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Program {
    Games,
    Setup,
}

impl Program {
    fn name(self) -> &'static str {
        if self == Program::Games { "Games" } else { "Setup" }
    }
}

/// A version to get, as the project signed it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    pub program: Program,
    pub version: Version,
    pub size: usize,
    pub sha256: [u8; 32],
}

/// The program's line in the list, if the key signed that list.
///
/// ```text
/// Scorpion's Rebar update 1
/// version 1.9.0
/// Games 940544 <SHA-256>
/// Setup 4951040 <SHA-256>
/// signature <of all above, RSA with SHA-256>
/// ```
pub fn read(list: &[u8], key: &Key, program: Program) -> Option<Offer> {
    const MARK: &[u8] = b"\nsignature ";
    let at = list.windows(MARK.len()).position(|w| w == MARK)?;
    let (text, signature) = (&list[..at + 1], &list[at + MARK.len()..]);
    let signature = hex(str::from_utf8(signature).ok()?.strip_suffix('\n')?)?;
    if !key.signed(text, &signature) {
        return None;
    }
    let mut lines = str::from_utf8(text).ok()?.lines();
    if lines.next()? != HEAD {
        return None;
    }
    // Nobody is offered a test.
    let version = Version::read(lines.next()?.strip_prefix("version ")?).filter(|v| v.1 == FINISHED)?;
    let (size, sha256) = lines.find_map(|l| l.strip_prefix(program.name())?.strip_prefix(' '))?.split_once(' ')?;
    let size = size.parse().ok().filter(|s| (1..=BIGGEST).contains(s))?;
    Some(Offer { program, version, size, sha256: hex(sha256)?.try_into().ok()? })
}

fn hex(text: &str) -> Option<Vec<u8>> {
    let digits: Option<Vec<u32>> = text.chars().map(|c| c.to_digit(16)).collect();
    digits.filter(|d| d.len().is_multiple_of(2)).map(|d| d.chunks(2).map(|d| (d[0] << 4 | d[1]) as u8).collect())
}

impl Offer {
    /// These are the very bytes the project signed.
    pub fn is(&self, data: &[u8]) -> bool {
        data.len() == self.size && sha256(data) == Some(self.sha256)
    }

    fn file(&self) -> String {
        format!("Scorpions-Rebar-{}-{}.exe", self.version, self.program.name())
    }
}

/// The newer version of this program, if there is one. Silent about everything else: no connection is no
/// reason to bother anybody.
pub fn look(program: Program) -> Option<Offer> {
    if switched_off() {
        return None;
    }
    let (from, key) = source();
    let list = get(&format!("{from}latest/download/{LIST}"), 1 << 16, &mut |_| ()).ok()?;
    read(&list, &key?, program).filter(|o| o.version > Version::mine())
}

/// Gets the new program into memory and checks it there. `tell` hears the percentage.
pub fn fetch(offer: &Offer, tell: &mut dyn FnMut(usize)) -> Result<Vec<u8>, String> {
    let url = format!("{}download/v{}/{}", source().0, offer.version, offer.file());
    let data = get(&url, offer.size, &mut |n| tell(n * 100 / offer.size))?;
    if offer.is(&data) { Ok(data) } else { Err(t!("What came is not the file the project signed.").into()) }
}

/// With this file there, these programs never ask GitHub for anything.
fn switched_off() -> bool {
    std::env::var_os("ProgramData").is_some_and(|p| Path::new(&p).join(r"Scorpions Rebar\no-updates.txt").exists())
}

/// Where the releases are, and the key. A test build takes others: `--update-from=http://127.0.0.1:8000/`
/// with `--update-key=test.cer`.
fn source() -> (String, Option<Key>) {
    #[cfg(debug_assertions)]
    {
        let given = |name: &str| std::env::args().find_map(|a| a.strip_prefix(name).map(String::from));
        if let (Some(from), Some(key)) = (given("--update-from="), given("--update-key=")) {
            return (from, fs::read(key).ok().and_then(|k| Key::of_certificate(&k)));
        }
    }
    (RELEASES.into(), Key::of_certificate(CERTIFICATE))
}

// In this one's place.

/// The new program lies where the old one was, and nobody can change it until it runs.
#[derive(Debug)]
pub struct Placed {
    held: Option<File>,
    place: PathBuf,
    before: PathBuf,
}

fn beside(place: &Path, end: &str) -> PathBuf {
    let mut name = place.as_os_str().to_owned();
    name.push(end);
    name.into()
}

fn before(place: &Path) -> PathBuf {
    beside(place, ".old-version")
}

/// Puts the new program there. Windows lets a running program's file get another name, but not be
/// overwritten. If anything fails, all is as it was.
pub fn place(place: &Path, data: &[u8]) -> Result<Placed, String> {
    let cannot = |e: std::io::Error| t!("This program's file could not be replaced: {0}", e);
    let (new, before) = (beside(place, ".new-version"), before(place));
    // Left behind by a try that was cut short.
    for left in [&new, &before] {
        match fs::remove_file(left) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(cannot(e)),
            _ => (),
        }
    }
    let write = || {
        let mut f = OpenOptions::new().write(true).create_new(true).open(&new)?;
        f.write_all(data)?;
        f.sync_all()
    };
    if let Err(e) = write().and_then(|_| fs::rename(place, &before)) {
        let _ = fs::remove_file(&new);
        return Err(cannot(e));
    }
    let mut placed = Placed { held: None, place: place.into(), before };
    // From here to its start the file may be read, but not written, renamed or deleted: this program is an
    // administrator, and what it starts is one too.
    let hold = || -> std::io::Result<Option<File>> {
        fs::rename(&new, place)?;
        let mut f = OpenOptions::new().read(true).share_mode(1).open(place)?;
        let mut there = Vec::new();
        f.read_to_end(&mut there)?;
        Ok((there == data).then_some(f))
    };
    let e = match hold() {
        Ok(Some(f)) => {
            placed.held = Some(f);
            return Ok(placed);
        }
        Ok(None) => t!("What came is not the file the project signed.").into(),
        Err(e) => cannot(e),
    };
    let _ = fs::remove_file(&new);
    placed.back();
    Err(e)
}

impl Placed {
    /// The old one is there again.
    pub fn back(mut self) {
        self.held = None;
        // Takes the place of what is there, if anything is.
        let _ = fs::rename(&self.before, &self.place);
    }

    /// Opens the new program, which waits for this one to end.
    pub fn start(self) -> Result<(), String> {
        match std::process::Command::new(&self.place).arg(format!("{AFTER}{}", std::process::id())).spawn() {
            Ok(_) => Ok(()),
            Err(e) => {
                self.back();
                Err(t!("Windows did not start the new version: {0}", e))
            }
        }
    }
}

/// This program is replaced and the new one opens: the caller ends now.
pub fn replace_me(data: &[u8]) -> Result<(), String> {
    let me = std::env::current_exe().map_err(|e| t!("This program's file could not be replaced: {0}", e))?;
    place(&me, data)?.start()
}

/// At the start of the program: if it took an older one's place just now, waits for that to end. Says
/// whether it did. The older one's file goes away.
pub fn arrived() -> bool {
    let older = std::env::args().find_map(|a| a.strip_prefix(AFTER)?.parse::<u32>().ok());
    if let Some(pid) = older {
        unsafe {
            let p = OpenProcess(0x10_0000, 0, pid);
            if !p.is_null() {
                let p = Open(p);
                WaitForSingleObject(p.0, 10_000);
            }
        }
    }
    if let Some(left) = std::env::current_exe().ok().map(|me| before(&me)).filter(|p| p.exists()) {
        // A virus scanner may still look at it.
        std::thread::spawn(move || {
            for _ in 0..20 {
                if fs::remove_file(&left).is_ok() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(500));
            }
        });
    }
    older.is_some()
}

// What the person reads.

pub fn button(o: &Offer) -> String {
    t!("Update to {0}", o.version)
}

pub fn progress(percent: usize) -> String {
    t!("Downloading: {0}%", percent)
}

pub fn question(o: &Offer) -> String {
    t!(
        "Version {0} is out. This is {1}.\n\nUpdate now? The new version comes from the project's page on GitHub, takes this one's place and opens by itself. Your settings stay as they are.",
        o.version,
        Version::mine()
    )
}

pub fn failed(e: &str) -> String {
    t!("The update did not work, and nothing was changed.\n\n{0}\n\nYou can also get the new version yourself: {1}", e, PAGE)
}

// From the internet, with Windows' own means: its certificates, its proxy settings.

#[link(name = "winhttp")]
unsafe extern "system" {
    fn WinHttpOpen(agent: *const u16, access: u32, proxy: *const u16, bypass: *const u16, flags: u32) -> HANDLE;
    fn WinHttpSetTimeouts(h: HANDLE, resolve: i32, connect: i32, send: i32, receive: i32) -> BOOL;
    fn WinHttpSetOption(h: HANDLE, option: u32, value: *const c_void, len: u32) -> BOOL;
    fn WinHttpConnect(h: HANDLE, server: *const u16, port: u16, zero: u32) -> HANDLE;
    fn WinHttpOpenRequest(h: HANDLE, verb: *const u16, path: *const u16, version: *const u16, from: *const u16, types: *const *const u16, flags: u32) -> HANDLE;
    fn WinHttpSendRequest(h: HANDLE, headers: *const u16, len: u32, data: *const c_void, data_len: u32, total: u32, context: usize) -> BOOL;
    fn WinHttpReceiveResponse(h: HANDLE, zero: *mut c_void) -> BOOL;
    fn WinHttpQueryHeaders(h: HANDLE, what: u32, name: *const u16, out: *mut c_void, len: *mut u32, index: *mut u32) -> BOOL;
    fn WinHttpReadData(h: HANDLE, out: *mut c_void, len: u32, done: *mut u32) -> BOOL;
    fn WinHttpCloseHandle(h: HANDLE) -> BOOL;
}

struct Net(HANDLE);

impl Drop for Net {
    fn drop(&mut self) {
        unsafe { WinHttpCloseHandle(self.0) };
    }
}

/// The parts of an address: encrypted or not, server, port, path. Only `https`, but for tests.
fn parts(url: &str) -> Option<(bool, &str, u16, &str)> {
    let (secure, rest) = match url.strip_prefix("https://") {
        Some(rest) => (true, rest),
        None if cfg!(any(test, debug_assertions)) => (false, url.strip_prefix("http://")?),
        None => return None,
    };
    let (server, path) = rest.split_at(rest.find('/')?);
    match server.split_once(':') {
        Some((server, port)) => Some((secure, server, port.parse().ok()?, path)),
        None => Some((secure, server, if secure { 443 } else { 80 }, path)),
    }
}

/// A file from the internet, `most` bytes at most. Nothing about the person or the PC goes along.
pub fn get(url: &str, most: usize, tell: &mut dyn FnMut(usize)) -> Result<Vec<u8>, String> {
    let away = || t!("GitHub could not be reached ({0}).", std::io::Error::last_os_error().raw_os_error().unwrap_or(0));
    let (secure, server, port, path) = parts(url).ok_or("not an address")?;
    let start = Instant::now();
    unsafe {
        let open = |h: HANDLE| if h.is_null() { Err(away()) } else { Ok(Net(h)) };
        let sure = |ok: BOOL| if ok == 0 { Err(away()) } else { Ok(()) };
        // With the proxy that Windows is set to.
        let session = open(WinHttpOpen(wide("Scorpions-Rebar").as_ptr(), 4, null(), null(), 0))?;
        sure(WinHttpSetTimeouts(session.0, 10_000, 10_000, 10_000, 15_000))?;
        let connection = open(WinHttpConnect(session.0, wide(server).as_ptr(), port, 0))?;
        let flags = if secure { 0x80_0000 } else { 0 };
        let request = open(WinHttpOpenRequest(connection.0, null(), wide(path).as_ptr(), null(), null(), null(), flags))?;
        // No cookies. GitHub's way on to its file server is followed, but never from https to http.
        let cookies = 1u32;
        sure(WinHttpSetOption(request.0, 63, (&raw const cookies).cast(), 4))?;
        sure(WinHttpSendRequest(request.0, null(), 0, null(), 0, 0, 0))?;
        sure(WinHttpReceiveResponse(request.0, null_mut()))?;
        let (mut status, mut len) = (0u32, 4u32);
        sure(WinHttpQueryHeaders(request.0, 19 | 0x2000_0000, null(), (&raw mut status).cast(), &mut len, null_mut()))?;
        if status != 200 {
            return Err(t!("GitHub could not be reached ({0}).", status));
        }
        let mut data = Vec::new();
        let mut piece = vec![0u8; 1 << 16];
        loop {
            let mut done = 0;
            sure(WinHttpReadData(request.0, piece.as_mut_ptr().cast(), piece.len() as u32, &mut done))?;
            if done == 0 {
                return Ok(data);
            }
            data.extend_from_slice(&piece[..done as usize]);
            if data.len() > most {
                return Err(t!("What came is not the file the project signed.").into());
            }
            if start.elapsed() > Duration::from_secs(300) {
                return Err(t!("GitHub could not be reached ({0}).", "5 min"));
            }
            tell(data.len());
        }
    }
}

// The key, with Windows' own means too.

#[repr(C)]
struct Blob {
    len: u32,
    data: *const u8,
}

#[repr(C)]
struct Algorithm {
    id: *const u8,
    parameters: Blob,
}

#[repr(C)]
struct PublicKeyInfo {
    algorithm: Algorithm,
    key: Blob,
    unused_bits: u32,
}

#[repr(C)]
struct CertInfo {
    version: u32,
    serial: Blob,
    algorithm: Algorithm,
    issuer: Blob,
    from: [u32; 2],
    to: [u32; 2],
    subject: Blob,
    key: PublicKeyInfo,
    // More follows, of no use here.
}

#[repr(C)]
struct CertContext {
    encoding: u32,
    data: *const u8,
    len: u32,
    info: *const CertInfo,
    store: HANDLE,
}

#[link(name = "crypt32")]
unsafe extern "system" {
    fn CertCreateCertificateContext(encoding: u32, data: *const u8, len: u32) -> *const CertContext;
    fn CertFreeCertificateContext(c: *const CertContext) -> BOOL;
    fn CryptImportPublicKeyInfoEx2(encoding: u32, info: *const PublicKeyInfo, flags: u32, aux: *const c_void, key: *mut HANDLE) -> BOOL;
}

#[link(name = "bcrypt")]
unsafe extern "system" {
    fn BCryptHash(algorithm: usize, secret: *const u8, secret_len: u32, data: *const u8, len: u32, out: *mut u8, out_len: u32) -> i32;
    fn BCryptVerifySignature(key: HANDLE, padding: *const c_void, hash: *const u8, hash_len: u32, signature: *const u8, len: u32, flags: u32) -> i32;
    fn BCryptDestroyKey(key: HANDLE) -> i32;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn OpenProcess(access: u32, inherit: BOOL, pid: u32) -> HANDLE;
    fn WaitForSingleObject(h: HANDLE, ms: u32) -> u32;
}

/// One of Windows' own, ready to use.
fn hash<const N: usize>(algorithm: usize, data: &[u8]) -> Option<[u8; N]> {
    let mut out = [0; N];
    let r = unsafe { BCryptHash(algorithm, null(), 0, data.as_ptr(), u32::try_from(data.len()).ok()?, out.as_mut_ptr(), N as u32) };
    (r == 0).then_some(out)
}

pub fn sha256(data: &[u8]) -> Option<[u8; 32]> {
    hash(0x41, data)
}

/// Only for a key's fingerprint, which the blue screens show in SHA-1.
pub fn sha1(data: &[u8]) -> Option<[u8; 20]> {
    hash(0x31, data)
}

/// The public half of an RSA key.
pub struct Key(pub HANDLE);

impl Key {
    pub fn of_certificate(certificate: &[u8]) -> Option<Key> {
        let mut key = null_mut();
        unsafe {
            let c = CertCreateCertificateContext(1, certificate.as_ptr(), certificate.len() as u32);
            if c.is_null() {
                return None;
            }
            let ok = CryptImportPublicKeyInfoEx2(1, &raw const (*(*c).info).key, 0, null(), &mut key);
            CertFreeCertificateContext(c);
            (ok != 0).then_some(Key(key))
        }
    }

    /// The key's owner signed this text (RSA, PKCS #1, SHA-256).
    pub fn signed(&self, text: &[u8], signature: &[u8]) -> bool {
        let Some(hash) = sha256(text) else { return false };
        let name = wide("SHA256");
        let padding = name.as_ptr();
        // 0: it is right. Everything else is a No.
        unsafe { BCryptVerifySignature(self.0, (&raw const padding).cast(), hash.as_ptr(), 32, signature.as_ptr(), signature.len() as u32, 2) == 0 }
    }
}

impl Drop for Key {
    fn drop(&mut self) {
        unsafe { BCryptDestroyKey(self.0) };
    }
}

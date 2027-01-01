//! The window of Scorpion's Rebar Setup: what it found, where it should go, "Make it", and then
//! what to do next.
//!
//! Scorpion's Rebar by Wallsy: https://github.com/Wallsy19/scorpions-rebar
//! Copyright (C) 2026 Wallsy. GNU General Public License, version 3 (LICENSE.md), with additional
//! terms under its section 7 (CREDIT.md): the line above stays in every copy and changed version.

#![windows_subsystem = "windows"]

use setup::lang::{self, LANGS, Lang};
use setup::package::Package;
use setup::pc::Pc;
use setup::targets::{Action, RULES, Target, targets};
use setup::update::{self, Offer, Program, Version};
use setup::win::*;
use setup::setting::{Card, State};
use setup::boot::{self, Act, Boot};
use setup::{amd, awake, disks, sleep, steps, t};
use std::cell::{Cell, RefCell};
use std::ptr::{null, null_mut};

const TITLE: &str = concat!("Scorpion's Rebar Setup ", env!("CARGO_PKG_VERSION"));

// Windows' own numbers.
const WM_DESTROY: u32 = 0x2;
const WM_PAINT: u32 = 0xf;
const WM_CLOSE: u32 = 0x10;
const WM_SETFONT: u32 = 0x30;
const WM_DRAWITEM: u32 = 0x2b;
const WM_COMMAND: u32 = 0x111;
const WM_TIMER: u32 = 0x113;
const WM_CTLCOLORBTN: u32 = 0x135;
const WM_CTLCOLORSTATIC: u32 = 0x138;
const WM_DEVICECHANGE: u32 = 0x219;
const WM_DPICHANGED: u32 = 0x2e0;
/// From the helper threads: a new list of drives; how far the work is; its end.
const FOUND: u32 = 0x8001;
const PROGRESS: u32 = 0x8002;
const FINISHED: u32 = 0x8003;
/// From the thread that looks for a newer version: its answer; how far the download is; its end.
const NEWER: u32 = 0x8005;
const LOADING: u32 = 0x8006;
const LOADED: u32 = 0x8007;

const CHILD: u32 = 0x5000_0000;
const TAB: u32 = 0x1_0000;
const GROUP: u32 = 0x2_0000;

// The controls.
const ABOUT: usize = 10;
const PLAIN: usize = 11;
const SECURE: usize = 12;
const LIST: usize = 13;
const AGAIN: usize = 14;
const HINT: usize = 15;
const BAR: usize = 16;
const STATUS: usize = 17;
const MAKE: usize = 1;
const CLOSE: usize = 2;
const HEAD1: usize = 20;
const HEAD2: usize = 21;
const HEAD3: usize = 22;
const TEXT: usize = 23;
const SETTING: usize = 24;
const SWITCH: usize = 25;
const BOOT: usize = 26;
const START: usize = 27;
const LANGUAGE: usize = 30;
const UPDATE: usize = 31;

const WIDTH: i32 = 620;
const HEIGHT: i32 = 560;
const BAND: i32 = 84;
const ROW: i32 = 46;

struct Found {
    pc: Pc,
    targets: Vec<Target>,
    /// The AMD cards that need a setting in Windows.
    amd: Vec<Card>,
    /// A laptop's NVIDIA card, which is better kept awake.
    awake: Vec<Card>,
    /// Whether the PC can start with the big window by itself, or does.
    boot: Option<Boot>,
    /// A stick or partition with an older version on it.
    older: Option<Older>,
}

#[derive(Clone)]
struct Older {
    target: Target,
    letter: char,
    version: Version,
    package: Package,
}

/// What the work left behind: where, which version, on what.
#[derive(Clone, Copy)]
struct Made {
    letter: char,
    package: Package,
    stick: bool,
}

#[derive(Default)]
struct App {
    window: Cell<isize>,
    controls: RefCell<Vec<(usize, isize)>>,
    fonts: Cell<[isize; 3]>,
    icon: Cell<isize>,
    found: RefCell<Option<Found>>,
    /// The person chose the version; a new look at the drives leaves it.
    chosen: Cell<bool>,
    looking: Cell<bool>,
    look_again: Cell<bool>,
    working: Cell<bool>,
    /// The work is done, and the last page is there.
    made: Cell<Option<Made>>,
    /// A newer version of this setup; whether GitHub has been asked; it is being put in this one's place.
    offer: RefCell<Option<Offer>>,
    answered: Cell<bool>,
    updating: Cell<bool>,
    /// The person was asked about the newer setup, and about the older stick.
    asked: Cell<(bool, bool)>,
    /// What could be clicked before the update began.
    before: RefCell<Vec<usize>>,
}

thread_local!(static APP: App = App::default());

fn app<R>(f: impl FnOnce(&App) -> R) -> R {
    APP.with(f)
}

fn window() -> HWND {
    app(|a| a.window.get()) as HWND
}

fn control(id: usize) -> HWND {
    app(|a| a.controls.borrow().iter().find(|c| c.0 == id).map_or(0, |c| c.1)) as HWND
}

fn say(id: usize, text: &str) {
    unsafe { SetWindowTextW(control(id), wide(text).as_ptr()) };
}

fn send(id: usize, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe { SendMessageW(control(id), message, w, l) }
}

fn enable(id: usize, on: bool) {
    unsafe { EnableWindow(control(id), on as BOOL) };
}

fn show(id: usize, on: bool) {
    unsafe { ShowWindow(control(id), if on { 5 } else { 0 }) };
}

fn ask(text: &str, kind: u32) -> i32 {
    unsafe { MessageBoxW(window(), wide(text).as_ptr(), wide(TITLE).as_ptr(), kind) }
}

fn main() {
    unsafe {
        // Windows' own DLLs only, never one that lies beside this program in Downloads.
        SetDefaultDllDirectories(0x800);
        update::arrived();
        InitCommonControlsEx(&INITCOMMONCONTROLSEX { size: 8, classes: 0x20 | 0x4000 });
        let instance = GetModuleHandleW(null());
        let class = wide("ScorpionsRebarSetup");
        let icon = |size| LoadImageW(instance, 1 as *const u16, 1, size, size, 0);
        RegisterClassExW(&WNDCLASSEXW {
            size: size_of::<WNDCLASSEXW>() as u32,
            style: 0,
            proc_: Some(procedure),
            cls_extra: 0,
            wnd_extra: 0,
            instance,
            icon: icon(32),
            cursor: LoadCursorW(null_mut(), 32512 as *const u16),
            background: GetSysColorBrush(5),
            menu: null(),
            class: class.as_ptr(),
            icon_small: icon(16),
        });
        app(|a| a.icon.set(icon(256) as isize));
        lang::set(first_language());

        let (w, h) = whole_size(GetDpiForSystem());
        let mut area = RECT::default();
        SystemParametersInfoW(0x30, 0, (&raw mut area).cast(), 0);
        let (x, y) = (area.left + (area.right - area.left - w) / 2, area.top + ((area.bottom - area.top - h) / 2).max(0));
        let h = CreateWindowExW(0, class.as_ptr(), wide(TITLE).as_ptr(), STYLE, x, y, w, h, null_mut(), null_mut(), instance, null());
        app(|a| a.window.set(h as isize));
        make_controls(instance);
        label();
        place_controls();
        ShowWindow(h, 5);
        look();
        let to = h as isize;
        std::thread::spawn(move || {
            let offer = Box::new(update::look(Program::Setup));
            PostMessageW(to as HWND, NEWER, 0, Box::into_raw(offer) as isize);
        });
        // Only in a test build: the last page, without any work before it.
        #[cfg(debug_assertions)]
        if std::env::args().any(|a| a == "--last-page") {
            let pc = Pc { uefi: Some(false), secure_boot: false, old_disk: true, encrypted: true, maker: "Gigabyte".into(), laptop: !cards().1.is_empty() };
            let (amd, awake) = cards();
            app(|a| *a.found.borrow_mut() = Some(Found { pc, targets: Vec::new(), amd, awake, boot: made_up_boot().flatten(), older: None }));
            finished(Ok(Made { letter: 'E', package: Package::Secure, stick: true }));
        }

        let mut m: MSG = std::mem::zeroed();
        while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
            if IsDialogMessageW(h, &mut m) == 0 {
                TranslateMessage(&m);
                DispatchMessageW(&m);
            }
        }
    }
}

/// A window of a fixed size, with a title, a close and a minimise button.
const STYLE: u32 = 0x02ca_0000;

/// The window with its frame, in the language of now.
fn whole_size(dpi: u32) -> (i32, i32) {
    let n = |n: i32| n * dpi as i32 / 96;
    let mut r = RECT { left: 0, top: 0, right: n(WIDTH), bottom: n(HEIGHT + 3 * lang::more()) };
    unsafe { AdjustWindowRectExForDpi(&mut r, STYLE, 0, 0, dpi) };
    (r.right - r.left, r.bottom - r.top)
}

/// Windows' own language. In a test build `--lang=es` takes another one.
fn first_language() -> Lang {
    #[cfg(debug_assertions)]
    if let Some(l) = std::env::args().find_map(|a| Lang::of_code(a.strip_prefix("--lang=")?)) {
        return l;
    }
    lang::windows()
}

/// The person picked a language: every text anew. The list of drives is read again for that.
fn speak(l: Lang) {
    if l == lang::now() || app(|a| a.working.get() || a.updating.get()) {
        return;
    }
    lang::set(l);
    let (w, h) = whole_size(unsafe { GetDpiForWindow(window()) });
    unsafe { SetWindowPos(window(), null_mut(), 0, 0, w, h, 0x16) };
    label();
    if let Some(made) = app(|a| a.made.get()) {
        last_page(made);
    } else {
        // What was picked is described in the old language: it has to be picked again.
        app(|a| {
            if let Some(f) = a.found.borrow_mut().as_mut() {
                f.targets.clear();
            }
        });
        send(LIST, 0x184, 0, 0);
        enable(MAKE, false);
        say(ABOUT, t!("Looking at this PC..."));
        show_setting(setting_now().is_some());
        show_boot(boot_now().is_some());
        look();
    }
    place_controls();
}

/// The texts that stay as they are.
fn label() {
    for (id, text) in [
        (HEAD1, t!("1.  Your PC")),
        (ABOUT, t!("Looking at this PC...")),
        (PLAIN, t!("Plain version: Secure Boot off")),
        (SECURE, t!("Secure Boot version: Secure Boot on")),
        (SWITCH, t!("Turn it on")),
        (START, t!("Try it")),
        (HEAD2, t!("2.  Where should it go?")),
        (AGAIN, t!("Look again")),
        (HEAD3, t!("3.  Make it")),
        (STATUS, steps::status(None)),
        (MAKE, t!("Make it")),
        (CLOSE, t!("Close")),
    ] {
        say(id, text);
    }
    say(HINT, &steps::hint(false));
    label_update();
}

unsafe fn make_controls(instance: HANDLE) {
    let list: [(usize, &str, u32, u32); 20] = [
        (HEAD1, "STATIC", 0, 0),
        // Only when there is a newer version.
        (UPDATE, "BUTTON", TAB | GROUP, 0),
        (ABOUT, "STATIC", 0x80, 0),
        // Automatic radio buttons, one group.
        (PLAIN, "BUTTON", 9 | TAB | GROUP, 0),
        (SECURE, "BUTTON", 9, 0),
        // Only with a card that needs a setting in Windows.
        (SETTING, "STATIC", 0x80 | GROUP, 0),
        (SWITCH, "BUTTON", TAB, 0),
        // Only with a stick or partition of ours, or an entry in the PC's boot list.
        (BOOT, "STATIC", 0x80 | GROUP, 0),
        (START, "BUTTON", TAB, 0),
        (HEAD2, "STATIC", GROUP, 0),
        (AGAIN, "BUTTON", TAB, 0),
        // Drawn by `draw_row`, with a text for screen readers; scrolls; tells when a row is picked.
        (LIST, "LISTBOX", 0x0020_0000 | 0x0001 | 0x0010 | 0x0040 | 0x0100 | TAB | GROUP, 0x200),
        (HINT, "STATIC", 0x80, 0),
        (HEAD3, "STATIC", 0, 0),
        (STATUS, "STATIC", 0x80, 0),
        (BAR, "msctls_progress32", 0, 0),
        (TEXT, "EDIT", 0x0020_0000 | 0x4 | 0x800 | TAB, 0),
        (MAKE, "BUTTON", 1 | TAB | GROUP, 0),
        (CLOSE, "BUTTON", TAB, 0),
        // A list that opens, to pick from only.
        (LANGUAGE, "COMBOBOX", 3 | TAB | GROUP, 0),
    ];
    for (id, class, style, ex) in list {
        let h = unsafe {
            CreateWindowExW(
                ex,
                wide(class).as_ptr(),
                null(),
                CHILD | style,
                0,
                0,
                10,
                10,
                window(),
                id as HANDLE,
                instance,
                null(),
            )
        };
        app(|a| a.controls.borrow_mut().push((id, h as isize)));
    }
    show(BAR, false);
    show(TEXT, false);
    enable(MAKE, false);
    for id in [SETTING, SWITCH, BOOT, START, UPDATE] {
        show(id, false);
    }
    for id in [PLAIN, SECURE] {
        enable(id, false);
    }
    for l in LANGS {
        send(LANGUAGE, 0x143, 0, wide(l.name()).as_ptr() as isize);
    }
    send(LANGUAGE, 0x14e, lang::now() as usize, 0);
}

fn scale() -> impl Fn(i32) -> i32 {
    let dpi = unsafe { GetDpiForWindow(window()) } as i32;
    move |n| n * dpi / 96
}

fn place_controls() {
    let s = scale();
    unsafe {
        let font = |height, weight| font(s(height), weight, lang::now().font());
        let old = app(|a| a.fonts.replace([font(13, 400), font(15, 600), font(24, 600)]));
        let fonts = app(|a| a.fonts.get());
        let done = app(|a| a.made.get().is_some());
        // As wide as in English, or as its text needs.
        let needs = |text: &str| (room(fonts[0], text, None).0 + s(22)) * 96 / s(96) + 1;
        let wide_enough = |id, least: i32| least.max(needs(&said(id)));
        // As wide as the longest of what it says.
        let update = app(|a| a.offer.borrow().as_ref().map(|o| needs(&update::button(o)).max(needs(&update::progress(100)))));
        let more = lang::more();
        let height = HEIGHT + 3 * more;
        let (switch, start, again) = (wide_enough(SWITCH, 100), wide_enough(START, 100), wide_enough(AGAIN, 100));
        let (make, close, plain) = (wide_enough(MAKE, 100), wide_enough(CLOSE, 100), wide_enough(PLAIN, 250));
        let (about, hint, status) = (steps::ABOUT_ROOM, steps::HINT_ROOM, steps::STATUS_ROOM);
        let (left, wide_) = (20, WIDTH - 40);
        // The lines about a card's setting and about the start each take the place of one row of the list.
        let second = if setting_now().is_some() { ROW } else { 0 };
        let line = second + if boot_now().is_some() { ROW } else { 0 };
        let places: [(usize, i32, i32, i32, i32); 20] = [
            (HEAD1, left, BAND + 12, wide_ - update.filter(|_| !done).map_or(0, |u| u + 10), 22),
            (UPDATE, WIDTH - 20 - update.unwrap_or(0), BAND + 7, update.unwrap_or(0), 26),
            (ABOUT, left, BAND + 36, about.0, about.1 + more),
            (PLAIN, left, BAND + 92 + more, plain, 22),
            (SECURE, left + plain + 10, BAND + 92 + more, wide_ - plain - 10, 22),
            (SETTING, left, BAND + 124 + more, wide_ - switch - 16, steps::AMD_ROOM.1),
            (SWITCH, WIDTH - 20 - switch, BAND + 126 + more, switch, 26),
            (BOOT, left, BAND + 124 + more + second, wide_ - start - 16, steps::AMD_ROOM.1),
            (START, WIDTH - 20 - start, BAND + 126 + more + second, start, 26),
            (HEAD2, left, BAND + 126 + more + line, wide_ - again - 10, 22),
            (AGAIN, WIDTH - 20 - again, BAND + 122 + more + line, again, 26),
            (LIST, left, BAND + 152 + more + line, wide_, 4 * ROW + 4 - line),
            (HINT, left, BAND + 346 + more, hint.0, hint.1 + more),
            (HEAD3, left, BAND + 390 + 2 * more, wide_, 22),
            (STATUS, left, BAND + 414 + 2 * more, status.0, status.1 + more),
            (BAR, left, height - 24, status.0, 8),
            (TEXT, left, BAND + 42, wide_, height - BAND - 42 - 60),
            (MAKE, WIDTH - 20 - close - 10 - make, height - 46, make, 30),
            (CLOSE, WIDTH - 20 - close, height - 46, close, 30),
            // With the room for its open list.
            (LANGUAGE, WIDTH - 14 - 150, 12, 150, 220),
        ];
        for (id, x, y, w, h) in places {
            let heading = [HEAD1, HEAD2, HEAD3].contains(&id);
            send(id, WM_SETFONT, fonts[heading as usize] as usize, 1);
            SetWindowPos(control(id), null_mut(), s(x), s(y), s(w), s(h), 0x14);
        }
        // A new font gives the text of the last page a margin of its own: none, as before.
        send(TEXT, 0xd3, 3, 0);
        // A row's height.
        send(LIST, 0x1a0, 0, s(ROW) as isize);
        for f in old.into_iter().filter(|&f| f != 0) {
            DeleteObject(f as HANDLE);
        }
        if !done {
            InvalidateRect(control(LIST), null(), 1);
        }
        InvalidateRect(window(), null(), 1);
    }
}

/// What a control says now.
fn said(id: usize) -> String {
    let mut text = [0u16; 300];
    send(id, 0xd, text.len(), text.as_mut_ptr() as isize);
    narrow(&text)
}

/// Reads the drives beside the window: one that sleeps can take seconds to answer.
fn look() {
    if app(|a| a.working.get() || a.updating.get() || a.made.get().is_some()) {
        return;
    }
    if app(|a| a.looking.replace(true)) {
        app(|a| a.look_again.set(true));
        return;
    }
    let h = window() as isize;
    std::thread::spawn(move || {
        let disks = disks::disks();
        let targets = targets(&disks, &RULES);
        let older = targets.iter().find_map(older);
        #[cfg(debug_assertions)]
        let older = made_up_older().or(older);
        let (amd, awake) = cards();
        let pc = Pc::read(&disks);
        let boot = boot_as_it_is(&disks, &targets, &pc);
        let found = Box::new(Found { pc, targets, amd, awake, boot, older });
        unsafe { PostMessageW(h as HWND, FOUND, 0, Box::into_raw(found) as isize) };
    });
}

/// Whether this place has an older version on it than this setup brings.
fn older(target: &Target) -> Option<Older> {
    let Action::Update { letter } = target.action else { return None };
    let (version, package) = Package::on_stick(&std::fs::read(format!("{letter}:\\READ ME FIRST.txt")).ok()?)?;
    (version < Version::mine()).then(|| Older { target: target.clone(), letter, version, package })
}

/// In a test build with `--older`: a stick that is not there, so that the work stops before it begins.
#[cfg(debug_assertions)]
fn made_up_older() -> Option<Older> {
    use setup::targets::*;
    if !std::env::args().any(|a| a == "--older") {
        return None;
    }
    let volume = Volume {
        letter: '?',
        label: String::new(),
        fs: "FAT32".into(),
        free: GB,
        in_use: false,
        encrypted: None,
        asleep: false,
        contents: Contents::Ours,
    };
    let part = Part { offset: MB, size: 28 * GB, kind: Kind::Data, active: false, logical: false, volume: Some(volume) };
    let disk = Disk {
        number: 99,
        name: "Stick".into(),
        serial: String::new(),
        bus: Bus::Usb,
        removable: true,
        size: 29 * GB,
        style: Style::Mbr(7),
        usable: (MB, 29 * GB),
        parts: vec![part],
        dynamic: false,
    };
    let target = targets(&[disk], &RULES).remove(0);
    Some(Older { target, letter: '?', version: Version::new([1, 5, 0]), package: Package::Secure })
}

fn found(new: Found) {
    app(|a| a.looking.set(false));
    if app(|a| a.look_again.replace(false)) {
        // This one may still be in the language of before.
        return look();
    }
    if app(|a| a.working.get() || a.updating.get() || a.made.get().is_some()) {
        return;
    }
    let picked = picked();
    let same = app(|a| a.found.borrow().as_ref().is_some_and(|f| f.targets == new.targets));
    say(ABOUT, &steps::about(&new.pc));
    if !app(|a| a.chosen.get()) {
        for (id, on) in [(PLAIN, !new.pc.secure_boot), (SECURE, new.pc.secure_boot)] {
            enable(id, true);
            send(id, 0xf1, on as usize, 0);
        }
    }
    let rows: Vec<String> = new.targets.iter().map(|t| format!("{}. {}", t.title, t.detail)).collect();
    let again = picked.and_then(|p| new.targets.iter().position(|t| *t == p));
    let before = app(|a| a.found.borrow_mut().replace(new)).map_or((false, false), |f| (!f.amd.is_empty() || !f.awake.is_empty(), f.boot.is_some()));
    show_setting(before.0);
    show_boot(before.1);
    if !same || rows.is_empty() {
        send(LIST, 0x184, 0, 0);
        for r in &rows {
            send(LIST, 0x180, 0, wide(r).as_ptr() as isize);
        }
        if let Some(i) = again {
            send(LIST, 0x186, i, 0);
        }
    }
    say(HINT, &steps::hint(rows.is_empty()));
    selected();
    offers();
}

/// Asks about what is newer, each once and one after the other, when nothing else is going on: first this
/// setup itself, then a stick with older files. A newer setup brings newer files for the stick.
fn offers() {
    let busy = app(|a| a.looking.get() || a.working.get() || a.updating.get() || a.made.get().is_some() || !a.answered.get());
    // While a box is open, the window behind it is off.
    if busy || unsafe { IsWindowEnabled(window()) } == 0 {
        return;
    }
    let (setup, stick) = app(|a| a.asked.get());
    if !setup && let Some(o) = app(|a| a.offer.borrow().clone()) {
        app(|a| a.asked.set((true, stick)));
        if ask(&update::question(&o), 4 | 0x20) == 6 {
            return update_now();
        }
    }
    // Windows would not let it work on a drive.
    let may = elevated();
    #[cfg(debug_assertions)]
    let may = may || std::env::args().any(|a| a == "--older");
    if stick || !may {
        return;
    }
    let Some(o) = app(|a| a.found.borrow().as_ref().and_then(|f| f.older.clone())) else { return };
    app(|a| a.asked.set((true, true)));
    if ask(&steps::older(o.letter, &o.version.to_string(), env!("CARGO_PKG_VERSION")), 4 | 0x20) == 6 {
        // The stick stays what it is, for Secure Boot or plain.
        work(o.target, o.package);
    }
}

fn label_update() {
    if let Some(o) = app(|a| a.offer.borrow().clone()) {
        say(UPDATE, &update::button(&o));
    }
}

/// Gets the newer version beside the window. Until it is there, only "Close" can be clicked.
fn update_now() {
    let Some(o) = app(|a| a.offer.borrow().clone()) else { return };
    if app(|a| a.working.get() || a.made.get().is_some() || a.updating.replace(true)) {
        return;
    }
    say(UPDATE, &update::progress(0));
    let on: Vec<usize> = [UPDATE, MAKE, LIST, AGAIN, PLAIN, SECURE, SWITCH, START, LANGUAGE]
        .into_iter()
        .filter(|id| unsafe { IsWindowEnabled(control(*id)) } != 0)
        .collect();
    on.iter().for_each(|id| enable(*id, false));
    app(|a| *a.before.borrow_mut() = on);
    let h = window() as isize;
    std::thread::spawn(move || {
        let mut last = 0;
        let data = update::fetch(&o, &mut |n| {
            if n != last {
                last = n;
                unsafe { PostMessageW(h as HWND, LOADING, n, 0) };
            }
        });
        unsafe { PostMessageW(h as HWND, LOADED, 0, Box::into_raw(Box::new(data)) as isize) };
    });
}

fn loaded(data: Result<Vec<u8>, String>) {
    match data.and_then(|d| update::replace_me(&d)) {
        // The new one is there and waits for this one to end.
        Ok(()) => unsafe {
            DestroyWindow(window());
        },
        Err(e) => {
            app(|a| a.updating.set(false));
            label_update();
            for id in app(|a| a.before.take()) {
                enable(id, true);
            }
            ask(&update::failed(&e), 0x30);
            look();
        }
    }
}

/// Where Windows keeps the settings: in a test build with `--amd` or `--laptop` a file of its own, with a
/// made-up card in it.
fn registry() -> isize {
    #[cfg(debug_assertions)]
    if std::env::args().any(|a| a.starts_with("--amd") || a == "--laptop") {
        static OWN: std::sync::OnceLock<isize> = std::sync::OnceLock::new();
        return *OWN.get_or_init(|| private_registry("window"));
    }
    LOCAL_MACHINE
}

/// The AMD cards that need a setting, and a laptop's NVIDIA card.
fn cards() -> (Vec<Card>, Vec<Card>) {
    #[cfg(debug_assertions)]
    if registry() != LOCAL_MACHINE {
        if std::env::args().any(|a| a == "--laptop") {
            // Made once: later it is only looked at again.
            static MADE: std::sync::OnceLock<Card> = std::sync::OnceLock::new();
            let c = MADE.get_or_init(|| {
                let (driver, version) = if std::env::args().any(|a| a == "--no-driver") { (r"HDAUDIO\FUNC_01", "10.0.26100.1") } else { (r"HDAUDIO\FUNC_01&VEN_10DE&DEV_0092", "1.4.6.6") };
                let c = awake::made_up(registry(), "0001", "NVIDIA GeForce RTX 2060", driver, version);
                if made_up_asleep() {
                    awake::switch(registry(), std::slice::from_ref(&c), true).unwrap();
                    setup::setting::restarted(registry());
                }
                c
            });
            return (Vec::new(), vec![awake::card(registry(), &c.name, &c.id, &c.key)]);
        }
        let driver = if std::env::args().any(|a| a == "--amd-no-driver") { r"PCI\CC_0300" } else { r"PCI\VEN_1002&DEV_67DF&REV_E7" };
        return (vec![amd::made_up(registry(), "0001", 0x67df, "Radeon RX 580 Series", driver)], Vec::new());
    }
    (amd::cards(), awake::cards())
}

/// In a test build with `--laptop --asleep`: the setting is on, and the card sleeps all the same.
#[cfg(debug_assertions)]
fn made_up_asleep() -> bool {
    std::env::args().any(|a| a == "--asleep")
}

/// How it is with a laptop's card.
fn awake_now() -> Option<awake::Now> {
    app(|a| {
        let found = a.found.borrow();
        let cards = &found.as_ref()?.awake;
        #[cfg(debug_assertions)]
        if made_up_asleep() {
            return awake::now_with(registry(), cards, |_| true);
        }
        awake::now(registry(), cards)
    })
}

/// The two settings this setup knows. There is one line for them: AMD's goes first, as without it the
/// window is there for nothing.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Which {
    Amd,
    Awake,
}

/// The setting for this PC's card, the card's name, and how it is.
fn setting_now() -> Option<(Which, String, State)> {
    app(|a| {
        let found = a.found.borrow();
        let f = found.as_ref()?;
        let one = |w, cards: &[Card]| Some((w, setup::setting::names(cards), setup::setting::state(cards)?));
        one(Which::Amd, &f.amd).or_else(|| one(Which::Awake, &f.awake))
    })
}

/// The line about it; `before`: it was there already.
fn show_setting(before: bool) {
    let now = setting_now();
    if before != now.is_some() {
        place_controls();
    }
    for id in [SETTING, SWITCH] {
        show(id, now.is_some());
    }
    if let Some((which, names, state)) = now {
        let (line, button) = match which {
            Which::Amd => steps::amd(&names, state),
            Which::Awake => steps::awake(&names, awake_now().unwrap_or(awake::Now::Off)),
        };
        say(SETTING, &line);
        if said(SWITCH) != button {
            say(SWITCH, button);
            place_controls();
        }
        enable(SWITCH, state != State::NoDriver);
    }
}

/// Asks, then turns the setting on or off. The new state is in `found` afterwards.
fn switch_setting(which: Which, names: &str, on: bool) {
    if registry() == LOCAL_MACHINE && !elevated() {
        ask(t!("Start this setup as administrator: without it, Windows does not let it change this setting."), 0x30);
        return;
    }
    if which == Which::Amd && on {
        let held: Vec<String> = cards().0.iter().filter_map(|c| amd::held_back(registry(), c)).collect();
        if !held.is_empty() {
            ask(&held.join("\n\n"), 0x30);
            return;
        }
    }
    let question = match which {
        Which::Amd => amd::question(names, on),
        Which::Awake => awake::question(names, on, app(|a| a.found.borrow().as_ref().is_some_and(|f| f.awake.iter().any(|c| c.windows)))),
    };
    if ask(&question, 4 | 0x100 | 0x20) != 6 {
        return;
    }
    let now = cards();
    let (result, done) = match which {
        Which::Amd => (amd::switch(registry(), &now.0, on), amd::done(on)),
        Which::Awake => (awake::switch(registry(), &now.1, on), awake::done(on)),
    };
    app(|a| {
        if let Some(f) = a.found.borrow_mut().as_mut() {
            (f.amd, f.awake) = cards();
        }
    });
    match result {
        Ok(()) => ask(done, 0x40),
        Err(e) => ask(&format!("{}\n\n{e}", t!("It did not work.")), 0x10),
    };
}

/// How it is with the start by itself, in the PC as it is right now.
fn boot_as_it_is(disks: &[setup::targets::Disk], targets: &[Target], pc: &Pc) -> Option<Boot> {
    #[cfg(debug_assertions)]
    if let Some(b) = made_up_boot() {
        return b;
    }
    if pc.uefi != Some(true) {
        return None;
    }
    boot::look(&boot::Board::open()?, LOCAL_MACHINE, disks, targets, pc, &boot::Around::read())
}

/// In a test build with `--boot=worked` and so on: a made-up answer. Nothing is written with it.
#[cfg(debug_assertions)]
fn made_up_boot() -> Option<Option<Boot>> {
    use setup::boot::{Hurdle, Now, One, Place};
    let what = std::env::args().find_map(|a| a.strip_prefix("--boot=").map(str::to_string))?;
    let (now, hurdle) = match &what[..] {
        "waits" => (Now::Waits, None),
        "worked" => (Now::Worked, None),
        "missed" => (Now::Missed, None),
        "first" => (Now::First { through: true }, None),
        "other" => (Now::First { through: false }, None),
        "behind" => (Now::Behind, None),
        "elsewhere" => (Now::Elsewhere, None),
        "fast" => (Now::Out, Some(Hurdle::Fast)),
        "window" => (Now::Out, Some(Hurdle::Window)),
        "several" => (Now::Out, Some(Hurdle::Several)),
        "files" => (Now::Out, Some(Hurdle::Files('E'))),
        "card" => (Now::Out, Some(Hurdle::Card)),
        "sleep" => (Now::Out, Some(Hurdle::Sleep(setup::rest::Rest { alone: true, lid: true, button: true }))),
        "first-card" => (Now::First { through: true }, Some(Hurdle::Card)),
        "none" => return Some(None),
        _ => (Now::Out, None),
    };
    let place = Place { letter: 'E', title: "E: \"REBAR\" USB stick, 28.6 GB, on a made-up stick".into(), entry: Vec::new() };
    // "several": for what is really in the PC and one that is not, with nothing in the way of any.
    let several = match hurdle {
        Some(Hurdle::Several) => targets(&disks::disks(), &RULES)
            .into_iter()
            .filter_map(|t| match t.action {
                Action::Update { letter } => Some(One { letter, place: Some(Place { letter, title: t.title, entry: Vec::new() }), hurdle: None }),
                _ => None,
            })
            .chain([One { letter: 'I', place: Some(place.clone()), hurdle: None }])
            .collect(),
        _ => Vec::new(),
    };
    Some(Some(Boot { now, hurdle, place: Some(place), fast: false, encrypted: true, open: false, laptop: registry() != LOCAL_MACHINE, several }))
}

/// With more than one stick or partition, for the one that is picked in the list.
fn boot_now() -> Option<Boot> {
    let boot = app(|a| a.found.borrow().as_ref().and_then(|f| f.boot.clone()))?;
    Some(boot.with(picked_letter()))
}

fn picked_letter() -> Option<char> {
    match picked()?.action {
        Action::Update { letter } => Some(letter),
        _ => None,
    }
}

/// The line about it; `before`: it was there already.
fn show_boot(before: bool) {
    let now = boot_now();
    if before != now.is_some() {
        place_controls();
    }
    for id in [BOOT, START] {
        show(id, now.is_some());
    }
    if let Some(b) = now {
        let (line, button) = steps::boot(&b);
        say(BOOT, &line);
        if said(START) != button {
            say(START, button);
            place_controls();
        }
        enable(START, b.act() != Act::Not);
    }
}

/// Asks, then changes the PC's boot list, if everything is still as the line says.
fn change_boot() {
    let (Some(b), letter) = (boot_now(), picked_letter()) else { return };
    let act = b.act();
    if let Some(how) = boot::how(act) {
        ask(&how, 0x40);
        return;
    }
    if act == Act::Not {
        return;
    }
    // After a try, or behind another one, "No" takes it out, and "Cancel" is what does nothing.
    let act = match (act, ask(&boot::question(&b), if act.or_out() { 3 | 0x200 | 0x20 } else { 4 | 0x100 | 0x20 })) {
        (_, 6) => act,
        (a, 7) if a.or_out() => Act::TakeOut,
        _ => return,
    };
    let disks = disks::disks();
    let targets = targets(&disks, &RULES);
    let pc = Pc::read(&disks);
    let result = if boot_as_it_is(&disks, &targets, &pc).map(|n| n.with(letter)).as_ref() != Some(&b) {
        Err(t!("Something about this PC has changed since you opened this window. Nothing was done: please look at the line again.").to_string())
    } else {
        change_boot_now(&b, act)
    };
    let now = boot_as_it_is(&disks, &targets, &pc);
    app(|a| {
        if let Some(f) = a.found.borrow_mut().as_mut() {
            f.boot = now;
        }
    });
    show_boot(true);
    match result {
        Ok(()) => ask(boot::done(act), 0x40),
        Err(e) => ask(&format!("{}\n\n{e}", t!("It did not work.")), 0x10),
    };
}

fn change_boot_now(b: &Boot, act: Act) -> Result<(), String> {
    #[cfg(debug_assertions)]
    if made_up_boot().is_some() {
        return Ok(());
    }
    let board = boot::Board::open().ok_or(t!("Start this setup as administrator: without it, Windows does not let it change this setting."))?;
    boot::work(&board, LOCAL_MACHINE, b, act, &|letter| boot::well(&format!("{letter}:\\")))
}

fn picked() -> Option<Target> {
    let i = send(LIST, 0x188, 0, 0);
    app(|a| a.found.borrow().as_ref().and_then(|f| f.targets.get(usize::try_from(i).ok()?).cloned()))
}

fn selected() {
    let t = picked();
    enable(MAKE, t.is_some());
    say(STATUS, steps::status(t.map(|t| t.action).as_ref()));
    show_boot(boot_now().is_some());
}

fn package() -> Package {
    if send(SECURE, 0xf0, 0, 0) == 1 { Package::Secure } else { Package::Plain }
}

fn make() {
    if app(|a| a.working.get() || a.made.get().is_some()) {
        return;
    }
    let Some(target) = picked() else { return };
    if !elevated() {
        ask(t!("Start this setup as administrator: without it, Windows does not let it set up a drive."), 0x30);
        return;
    }
    let (question, risky) = steps::question(&target);
    // "No" is the answer unless the person picks "Yes".
    if ask(&question, 4 | 0x100 | if risky { 0x30 } else { 0x20 }) != 6 {
        return;
    }
    work(target, package());
}

/// Does it, beside the window.
fn work(target: Target, package: Package) {
    let Some(pc) = app(|a| a.found.borrow().as_ref().map(|f| f.pc.clone())) else { return };
    app(|a| a.working.set(true));
    for id in [MAKE, CLOSE, LIST, AGAIN, PLAIN, SECURE, SWITCH, START, LANGUAGE, UPDATE] {
        enable(id, false);
    }
    show(BAR, true);
    let h = window() as isize;
    std::thread::spawn(move || {
        let mut tell = |text: &str, part: u32| {
            let text = Box::into_raw(Box::new(text.to_string()));
            unsafe { PostMessageW(h as HWND, PROGRESS, part as usize, text as isize) };
        };
        let result = setup::work::run(&target, package, pc.old_way(), &RULES, &mut tell);
        let result = Box::new(result.map(|letter| Made { letter, package, stick: target.stick }));
        unsafe { PostMessageW(h as HWND, FINISHED, 0, Box::into_raw(result) as isize) };
    });
}

fn finished(result: Result<Made, String>) {
    app(|a| a.working.set(false));
    show(BAR, false);
    enable(CLOSE, true);
    enable(LANGUAGE, true);
    let first_page = || {
        for id in [LIST, AGAIN, PLAIN, SECURE, UPDATE] {
            enable(id, true);
        }
        show_setting(setting_now().is_some());
        show_boot(boot_now().is_some());
    };
    if let Ok(made) = &result {
        ask_for_sleep(made.letter);
    }
    match result {
        Err(e) => {
            first_page();
            say(STATUS, t!("It did not work."));
            ask(&format!("{}\n\n{e}", t!("It did not work.")), 0x10);
            look();
        }
        Ok(made) if boot_now().is_some_and(|b| b.goes_on(made.letter)) => {
            first_page();
            let text = t!("{0}: has the files of this setup now.", made.letter);
            say(STATUS, &text);
            ask(&text, 0x40);
            look();
        }
        Ok(made) => {
            app(|a| a.made.set(Some(made)));
            // The other half for these cards: without it, the window would be there for nothing.
            if let Some((which, names, State::Off)) = setting_now() {
                say(STATUS, match which {
                    Which::Amd => t!("It is ready. One more thing, for your AMD card."),
                    Which::Awake => t!("It is ready. One more thing, for your laptop."),
                });
                switch_setting(which, &names, true);
            }
            for id in [UPDATE, ABOUT, PLAIN, SECURE, SETTING, SWITCH, BOOT, START, HEAD2, AGAIN, LIST, HINT, HEAD3, STATUS, MAKE] {
                show(id, false);
            }
            last_page(made);
            place_controls();
            show(TEXT, true);
            unsafe {
                SetFocus(control(CLOSE));
                InvalidateRect(window(), null(), 1);
            }
        }
    }
}

/// On a board where nobody has tried the fix for sleep yet, it is only for those who want to.
fn ask_for_sleep(letter: char) {
    let laptop = app(|a| a.found.borrow().as_ref().is_none_or(|f| f.pc.laptop));
    if !sleep::asks(&sleep::here(), laptop) || ask(sleep::question(), 4 | 0x100 | 0x20) != 6 {
        return;
    }
    if let Err(e) = sleep::note_all(&format!("{letter}:\\")) {
        ask(&format!("{}\n\n{e}", t!("It did not work.")), 0x10);
    }
}

/// What to do next.
fn last_page(made: Made) {
    let Some(pc) = app(|a| a.found.borrow().as_ref().map(|f| f.pc.clone())) else { return };
    say(HEAD1, t!("Done. What to do now:"));
    let amd = setting_now().filter(|n| n.0 == Which::Amd).map(|n| n.2);
    let held = cards().0.iter().any(|c| amd::held_back(registry(), c).is_some());
    say(TEXT, &steps::next(&pc, made.package, made.stick, made.letter, amd, awake_now(), held));
}

unsafe fn draw_row(d: &DRAWITEMSTRUCT) {
    let s = scale();
    let row = app(|a| a.found.borrow().as_ref().and_then(|f| f.targets.get(d.item_id as usize).cloned()));
    let on = d.state & 1 != 0;
    let off = d.state & 4 != 0;
    unsafe {
        FillRect(d.hdc, &d.rect, GetSysColorBrush(if on { 13 } else { 5 }));
        let Some(t) = row else { return };
        SetBkMode(d.hdc, 1);
        let fonts = app(|a| a.fonts.get());
        let before = SelectObject(d.hdc, fonts[0] as HANDLE);
        let line = |text: &str, top: i32, colour: u32| {
            SetTextColor(d.hdc, colour);
            let mut r = RECT { left: d.rect.left + s(8), top: d.rect.top + s(top), right: d.rect.right - s(6), bottom: d.rect.bottom };
            // One line, cut with "..." where it is too long, "&" as it is.
            DrawTextW(d.hdc, wide(text).as_ptr(), -1, &mut r, 0x20 | 0x8000 | 0x800);
        };
        let plain = GetSysColor(if off { 17 } else if on { 14 } else { 8 });
        let erases = matches!(t.action, Action::Stick { .. });
        line(&t.title, 4, plain);
        line(&t.detail, 23, if on || off { plain } else if erases { 0x00_00_c0 } else { 0x60_60_60 });
        SelectObject(d.hdc, before);
        if d.state & 0x10 != 0 && d.state & 0x200 == 0 {
            DrawFocusRect(d.hdc, &d.rect);
        }
    }
}

unsafe fn paint(h: HWND) {
    let s = scale();
    unsafe {
        let mut p: PAINTSTRUCT = std::mem::zeroed();
        let dc = BeginPaint(h, &mut p);
        let mut r = RECT::default();
        GetClientRect(h, &mut r);
        r.bottom = s(BAND);
        let black = CreateSolidBrush(0);
        FillRect(dc, &r, black);
        DeleteObject(black);
        DrawIconEx(dc, s(14), s(8), app(|a| a.icon.get()) as HANDLE, s(68), s(68), 0, null_mut(), 3);
        SetBkMode(dc, 1);
        let fonts = app(|a| a.fonts.get());
        let line = |text: &str, top: i32, font: isize, colour: u32| {
            let before = SelectObject(dc, font as HANDLE);
            SetTextColor(dc, colour);
            let mut r = RECT { left: s(98), top: s(top), right: r.right, bottom: s(BAND) };
            DrawTextW(dc, wide(text).as_ptr(), -1, &mut r, 0x20 | 0x800);
            SelectObject(dc, before);
        };
        // In a language that no native speaker has checked there is a third line.
        let up = if lang::checked(lang::now()) { 0 } else { 8 };
        line("Scorpion's Rebar", 14 - up, fonts[2], 0xff_ff_ff);
        line(
            &t!("Setup {0}   -   Resizable BAR for NVIDIA, AMD and Arc cards, with nothing flashed", env!("CARGO_PKG_VERSION")),
            48 - up,
            fonts[0],
            0xc0_c0_c0,
        );
        if up != 0 {
            line(&lang::unchecked(), 59, fonts[0], 0x70_c0_f0);
        }
        EndPaint(h, &p);
    }
}

unsafe extern "system" fn procedure(h: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match message {
            WM_PAINT => paint(h),
            WM_DRAWITEM => {
                draw_row(&*(l as *const DRAWITEMSTRUCT));
                return 1;
            }
            WM_CTLCOLORSTATIC | WM_CTLCOLORBTN => {
                SetBkMode(w as HANDLE, 1);
                SetTextColor(w as HANDLE, GetSysColor(8));
                return GetSysColorBrush(5) as LRESULT;
            }
            WM_COMMAND => match (w & 0xffff, w >> 16) {
                (MAKE, 0) => make(),
                (CLOSE, 0) => {
                    PostMessageW(h, WM_CLOSE, 0, 0);
                }
                (AGAIN, 0) => look(),
                (UPDATE, 0) => update_now(),
                (SWITCH, 0) => {
                    if let Some((which, names, state)) = setting_now() {
                        switch_setting(which, &names, state == State::Off);
                        show_setting(true);
                    }
                }
                (START, 0) => change_boot(),
                (PLAIN | SECURE, 0) => app(|a| a.chosen.set(true)),
                (LIST, 1) => selected(),
                (LANGUAGE, 1) => {
                    if let Some(l) = LANGS.get(send(LANGUAGE, 0x147, 0, 0) as usize) {
                        speak(*l);
                    }
                }
                _ => (),
            },
            // Something was plugged in or out: look when it has settled.
            WM_DEVICECHANGE => {
                SetTimer(h, 1, 1200, null());
                return 1;
            }
            WM_TIMER => {
                KillTimer(h, 1);
                look();
            }
            WM_DPICHANGED => {
                let r = &*(l as *const RECT);
                SetWindowPos(h, null_mut(), r.left, r.top, r.right - r.left, r.bottom - r.top, 0x14);
                place_controls();
            }
            FOUND => found(*Box::from_raw(l as *mut Found)),
            PROGRESS => {
                say(STATUS, &Box::from_raw(l as *mut String));
                send(BAR, 0x402, w, 0);
            }
            NEWER => {
                let new = *Box::from_raw(l as *mut Option<Offer>);
                let there = new.is_some() && app(|a| a.made.get().is_none());
                app(|a| {
                    a.answered.set(true);
                    *a.offer.borrow_mut() = new;
                });
                label_update();
                enable(UPDATE, !app(|a| a.working.get()));
                show(UPDATE, there);
                place_controls();
                offers();
            }
            LOADING => say(UPDATE, &update::progress(w)),
            LOADED => loaded(*Box::from_raw(l as *mut Result<Vec<u8>, String>)),
            FINISHED => finished(*Box::from_raw(l as *mut Result<Made, String>)),
            WM_CLOSE => {
                if app(|a| a.working.get()) {
                    ask(t!("It is still working. Please wait until it is done."), 0x40);
                } else {
                    DestroyWindow(h);
                }
            }
            WM_DESTROY => PostQuitMessage(0),
            _ => return DefWindowProcW(h, message, w, l),
        }
        0
    }
}

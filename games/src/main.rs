//! The window of Scorpion's Rebar Games: is the card's big window open, a switch for each game and
//! one for all, "Find the best", and the results to send.

#![windows_subsystem = "windows"]

use games::amd;
use games::card::{self, Card};
use games::driver::Nvidia;
use games::fps::{self, Fps};
use games::guide::Guide;
use games::radeon::{Radeon, Way};
use games::report;
use games::store::{Game, Run, Store};
use games::switch::{self, LEVELS, Level, State, file};
use games::sys::{self, *};
use games::win::*;
use games::find;
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

const VERSION: &str = env!("CARGO_PKG_VERSION");
const TITLE: &str = concat!("Scorpion's Rebar Games ", env!("CARGO_PKG_VERSION"));

// Windows' own numbers.
const WM_DESTROY: u32 = 0x2;
const WM_ACTIVATE: u32 = 0x6;
const WM_PAINT: u32 = 0xf;
const WM_CLOSE: u32 = 0x10;
const WM_SETFONT: u32 = 0x30;
const WM_DRAWITEM: u32 = 0x2b;
const WM_KEYDOWN: u32 = 0x100;
const WM_COMMAND: u32 = 0x111;
const WM_CTLCOLORBTN: u32 = 0x135;
const WM_CTLCOLORSTATIC: u32 = 0x138;
const WM_LBUTTONDOWN: u32 = 0x201;
const WM_LBUTTONDBLCLK: u32 = 0x203;
const WM_DPICHANGED: u32 = 0x2e0;
const WM_HOTKEY: u32 = 0x312;
/// From the helper threads: the card and the games; a measurement's end; an AMD card, looked at again.
const FOUND: u32 = 0x8001;
const MEASURED: u32 = 0x8002;
const CHECKED: u32 = 0x8003;
/// In a test build with a made-up card: as Ctrl+Alt+B, with this program in front.
#[cfg(debug_assertions)]
const MEASURE_THIS: u32 = 0x8004;

const CHILD: u32 = 0x5000_0000;
const TAB: u32 = 0x1_0000;
const GROUP: u32 = 0x2_0000;

// The controls.
const ABOUT: usize = 10;
const LIST: usize = 13;
const ADD: usize = 14;
const HINT: usize = 15;
const STATUS: usize = 17;
const UNDO: usize = 18;
const RESULTS: usize = 19;
const CLOSE: usize = 2;
const HEAD1: usize = 20;
const HEAD2: usize = 21;
const HEAD3: usize = 22;
const TEXT: usize = 23;
const COPY: usize = 24;
const SAVE: usize = 25;
const BACK: usize = 26;
const ALL: usize = 27;
const FIND: usize = 28;

const MAIN_PAGE: &[usize] = &[ABOUT, HEAD2, ALL, ADD, LIST, HINT, HEAD3, FIND, STATUS, UNDO, RESULTS, CLOSE];
const RESULTS_PAGE: &[usize] = &[TEXT, COPY, SAVE, BACK];

const WIDTH: i32 = 720;
const HEIGHT: i32 = 634;
const BAND: i32 = 84;
const ROW: i32 = 46;
/// The switch at the right end of a row, and one of its places.
const SWITCH: i32 = LEVELS.len() as i32 * PLACE;
const PLACE: i32 = 50;
/// A minute; in a test build a few seconds.
const SECONDS: u64 = if cfg!(debug_assertions) { 6 } else { 60 };

const HINT_TEXT: &str = "On: as NVIDIA does it, with about 1 GB of the big window. 1.5 GB and Full: with more of it. It counts from the \
    game's next start. Some games gain, some get slower. Undo everything puts NVIDIA's settings back.";
const MEASURE_TEXT: &str = "Pick a game above and click Find the best. It measures the game with each setting, one after the \
    other, tells you each step, and leaves it at the best: faster, or as fast and smoother. Then send us the results: they \
    show which games gain.";

const FIND_TEXT: &str = "Find the best";
const ALL_TEXT: &str = "Turn on for all my games";

struct Row {
    game: Game,
    state: State,
}

struct Found {
    /// `None`: nothing can be switched.
    card: Option<Card>,
    rows: Vec<Row>,
}

struct Measured {
    game: Game,
    level: Level,
    result: Result<Fps, String>,
}

#[derive(Default)]
struct App {
    window: Cell<isize>,
    controls: RefCell<Vec<(usize, isize)>>,
    fonts: Cell<[isize; 4]>,
    icon: Cell<isize>,
    card: RefCell<Option<Card>>,
    rows: RefCell<Vec<Row>>,
    store: RefCell<Store>,
    looking: Cell<bool>,
    look_again: Cell<bool>,
    measuring: Cell<bool>,
    /// Another program has Ctrl+Alt+B.
    no_key: Cell<bool>,
    guide: RefCell<Option<Guide>>,
}

thread_local!(static APP: App = App::default());
static CANCEL: AtomicBool = AtomicBool::new(false);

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

// What is remembered.

fn home() -> Option<PathBuf> {
    // A made-up card leaves the real notes alone.
    #[cfg(debug_assertions)]
    if made_up().is_some() {
        return Some(std::env::temp_dir().join("scorpions-rebar-made-up"));
    }
    Some(Path::new(&folder(SHARED)?).join("Scorpions Rebar"))
}

/// The whole file is written anew beside the old one, and then takes its place.
fn keep(s: &Store) -> Result<(), String> {
    let write = || {
        let home = home().ok_or_else(|| std::io::Error::other("no ProgramData folder"))?;
        std::fs::create_dir_all(&home)?;
        std::fs::write(home.join("games.new"), s.text())?;
        std::fs::rename(home.join("games.new"), home.join("games.txt"))
    };
    write().map_err(|e| format!("Its notes could not be saved, so nothing was changed: {e}"))
}

/// A copy of all NVIDIA settings before the first change, for the worst case.
fn copy_of_all(d: &Nvidia) -> Result<(), String> {
    let home = home().ok_or("There is no ProgramData folder.")?;
    std::fs::create_dir_all(&home).map_err(|e| e.to_string())?;
    let path = home.join("nvidia-settings-before.nvidia");
    if path.exists() { Ok(()) } else { d.export(path.to_str().ok_or("The folder's name cannot be used.")?) }
}

fn main() {
    unsafe {
        // Windows' own DLLs only, never one that lies beside this program in Downloads.
        SetDefaultDllDirectories(0x800);
        InitCommonControlsEx(&INITCOMMONCONTROLSEX { size: 8, classes: 0x4000 });
        let instance = GetModuleHandleW(null());
        let class = wide("ScorpionsRebarGames");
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

        // A window of a fixed size, with a title, a close and a minimise button.
        let style = 0x02ca_0000;
        let dpi = GetDpiForSystem() as i32;
        let mut r = RECT { left: 0, top: 0, right: WIDTH * dpi / 96, bottom: HEIGHT * dpi / 96 };
        AdjustWindowRectExForDpi(&mut r, style, 0, 0, dpi as u32);
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        let mut area = RECT::default();
        SystemParametersInfoW(0x30, 0, (&raw mut area).cast(), 0);
        let (x, y) = (area.left + (area.right - area.left - w) / 2, area.top + ((area.bottom - area.top - h) / 2).max(0));
        let h = CreateWindowExW(0, class.as_ptr(), wide(TITLE).as_ptr(), style, x, y, w, h, null_mut(), null_mut(), instance, null());
        app(|a| a.window.set(h as isize));
        let text = home().and_then(|p| std::fs::read_to_string(p.join("games.txt")).ok()).unwrap_or_default();
        app(|a| *a.store.borrow_mut() = Store::parse(&text));
        make_controls(instance);
        place_controls();
        ShowWindow(h, 5);
        // One that a crash left behind.
        fps::stop();
        // Ctrl+Alt+B, once for each press.
        let taken = RegisterHotKey(h, 1, 0x4003, b'B' as u32) == 0;
        #[cfg(debug_assertions)]
        let taken = taken && made_up().is_none();
        if taken {
            app(|a| a.no_key.set(true));
            say(STATUS, "Another program uses Ctrl+Alt+B, so games cannot be measured. Close that program and start this one again.");
        }
        look();

        let mut m: MSG = std::mem::zeroed();
        while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
            if IsDialogMessageW(h, &mut m) == 0 {
                TranslateMessage(&m);
                DispatchMessageW(&m);
            }
        }
    }
}

unsafe fn make_controls(instance: HANDLE) {
    let list: [(usize, &str, &str, u32, u32); 17] = [
        (HEAD1, "STATIC", "1.  The big window", 0, 0),
        (ABOUT, "STATIC", "Looking at this PC...", 0x80, 0),
        (HEAD2, "STATIC", "2.  Your games", 0, 0),
        (ALL, "BUTTON", ALL_TEXT, TAB, 0),
        (ADD, "BUTTON", "Add a game...", TAB, 0),
        // Drawn by `draw_row`, with a text for screen readers; scrolls; tells when a row is picked.
        (LIST, "LISTBOX", "", 0x0020_0000 | 0x0001 | 0x0010 | 0x0040 | 0x0100 | TAB | GROUP, 0x200),
        (HINT, "STATIC", HINT_TEXT, 0x80, 0),
        (HEAD3, "STATIC", "3.  What is best?", 0, 0),
        (FIND, "BUTTON", FIND_TEXT, TAB, 0),
        (STATUS, "STATIC", MEASURE_TEXT, 0x80, 0),
        (TEXT, "EDIT", "", 0x0020_0000 | 0x4 | 0x800 | TAB, 0x200),
        (UNDO, "BUTTON", "Undo everything", TAB | GROUP, 0),
        (RESULTS, "BUTTON", "Results to send...", TAB, 0),
        (CLOSE, "BUTTON", "Close", TAB, 0),
        (COPY, "BUTTON", "Copy", TAB | GROUP, 0),
        (SAVE, "BUTTON", "Save on the desktop", TAB, 0),
        (BACK, "BUTTON", "Back", TAB, 0),
    ];
    for (id, class, text, style, ex) in list {
        let h = unsafe {
            CreateWindowExW(
                ex,
                wide(class).as_ptr(),
                wide(text).as_ptr(),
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
    unsafe { SetWindowSubclass(control(LIST), list_procedure, 1, 0) };
    page(false);
}

/// The games, or the results to send.
fn page(results: bool) {
    for (ids, on) in [(MAIN_PAGE, !results), (RESULTS_PAGE, results)] {
        for id in ids {
            show(*id, on);
        }
    }
    say(HEAD1, if results { "Results to send" } else { "1.  The big window" });
    buttons();
}

fn buttons() {
    let (changed, games) = app(|a| (!a.store.borrow().changes.is_empty(), !a.rows.borrow().is_empty()));
    let (guided, looking) = (guided(), app(|a| a.looking.get()));
    let amd = radeon().map(|r| r.way);
    enable(UNDO, changed && !looking && !guided && amd.is_none());
    let (text, can) = amd.map_or((ALL_TEXT, games), report::button_amd);
    say(ALL, text);
    // AMD Software is needed in the middle of "Find the best".
    enable(ALL, can && !looking && (!guided || amd == Some(Way::Software)));
    enable(FIND, guided || games && !looking && !matches!(amd, Some(Way::Setting(_))));
    say(FIND, if guided { "Stop" } else { FIND_TEXT });
}

fn scale() -> impl Fn(i32) -> i32 {
    let dpi = unsafe { GetDpiForWindow(window()) } as i32;
    move |n| n * dpi / 96
}

fn place_controls() {
    let s = scale();
    unsafe {
        let font = |height, weight, face| CreateFontW(-s(height), 0, 0, 0, weight, 0, 0, 0, 1, 0, 0, 5, 0, wide(face).as_ptr()) as isize;
        let old = app(|a| a.fonts.replace([font(13, 400, "Segoe UI"), font(15, 600, "Segoe UI"), font(24, 600, "Segoe UI"), font(12, 400, "Consolas")]));
        let fonts = app(|a| a.fonts.get());
        let (left, wide_, foot) = (20, WIDTH - 40, HEIGHT - 46);
        let places: [(usize, i32, i32, i32, i32); 17] = [
            (HEAD1, left, BAND + 12, wide_, 22),
            (ABOUT, left, BAND + 36, wide_, 38),
            (HEAD2, left, BAND + 84, 250, 22),
            (ALL, WIDTH - 20 - 110 - 10 - 180, BAND + 79, 180, 26),
            (ADD, WIDTH - 20 - 110, BAND + 79, 110, 26),
            (LIST, left, BAND + 110, wide_, 5 * ROW + 4),
            (HINT, left, BAND + 350, wide_, 36),
            (HEAD3, left, BAND + 401, 250, 22),
            (FIND, WIDTH - 20 - 110, BAND + 396, 110, 26),
            (STATUS, left, BAND + 428, wide_, 70),
            (TEXT, left, BAND + 42, wide_, HEIGHT - BAND - 42 - 60),
            (UNDO, left, foot, 130, 30),
            (RESULTS, left + 140, foot, 140, 30),
            (CLOSE, WIDTH - 20 - 100, foot, 100, 30),
            (COPY, left, foot, 100, 30),
            (SAVE, left + 110, foot, 160, 30),
            (BACK, WIDTH - 20 - 100, foot, 100, 30),
        ];
        for (id, x, y, w, h) in places {
            let font = if id == TEXT { 3 } else { [HEAD1, HEAD2, HEAD3].contains(&id) as usize };
            send(id, WM_SETFONT, fonts[font] as usize, 1);
            SetWindowPos(control(id), null_mut(), s(x), s(y), s(w), s(h), 0x14);
        }
        // A row's height.
        send(LIST, 0x1a0, 0, s(ROW) as isize);
        for f in old.into_iter().filter(|&f| f != 0) {
            DeleteObject(f as HANDLE);
        }
        InvalidateRect(control(LIST), null(), 1);
        InvalidateRect(window(), null(), 1);
    }
}

/// Looks for the card and the games beside the window: many files can take a few seconds.
fn look() {
    if app(|a| a.looking.replace(true)) {
        app(|a| a.look_again.set(true));
        return;
    }
    buttons();
    let h = window() as isize;
    let added = app(|a| a.store.borrow().added.clone());
    std::thread::spawn(move || {
        let driver = Nvidia::open();
        let card = read_card(driver.as_ref().ok().map(switch::Driver::version));
        let amd = card.as_ref().filter(|c| c.amd.is_some()).map(all_alike);
        let rows = find::games(&added).into_iter().map(|game| {
            let state = amd.clone().or_else(|| Some(switch::state(driver.as_ref().ok()?, &game.path))).unwrap_or_default();
            Row { game, state }
        });
        let found = Box::new(Found { rows: rows.collect(), card });
        unsafe { PostMessageW(h as HWND, FOUND, 0, Box::into_raw(found) as isize) };
    });
}

fn found(new: Found) {
    app(|a| a.looking.set(false));
    if app(|a| a.look_again.replace(false)) {
        return look();
    }
    say(ABOUT, &report::about(new.card.as_ref()));
    let first = app(|a| {
        *a.rows.borrow_mut() = new.rows;
        a.card.replace(new.card).is_none()
    });
    if first && !app(|a| a.no_key.get()) && let Some(r) = radeon() {
        say(STATUS, report::measuring_amd(r.way));
    }
    fill(None);
    interrupted();
    buttons();
}

// With an AMD card: one switch for all games.

fn radeon() -> Option<Radeon> {
    app(|a| a.card.borrow().as_ref().and_then(|c| c.amd))
}

fn amd_level() -> Option<Level> {
    app(|a| a.card.borrow().as_ref().and_then(Card::level))
}

/// What every game has with this AMD card.
fn all_alike(card: &Card) -> State {
    State { level: card.level().unwrap_or_default(), ..State::default() }
}

/// In a test build, `--amd` shows this window as with an RX 6700 XT, `--amd-closed` without its big window,
/// and `--amd-old` as with an RX 580, whose setting is then in a registry file of its own.
#[cfg(debug_assertions)]
fn made_up() -> Option<String> {
    std::env::args().find(|a| a.starts_with("--amd"))
}

#[cfg(debug_assertions)]
fn made_up_frames(level: Level) -> Result<Fps, String> {
    std::thread::sleep(Duration::from_secs(1));
    let average = if level == Level::On { 71.3 } else { 65.2 };
    Ok(Fps { average, low: average * 0.7, frames: 4000, seconds: 60.0 })
}

/// Where the made-up card's Smart Access Memory is off.
#[cfg(debug_assertions)]
static MADE_OFF: AtomicBool = AtomicBool::new(false);

fn registry() -> isize {
    #[cfg(debug_assertions)]
    if made_up().is_some() {
        static OWN: std::sync::OnceLock<isize> = std::sync::OnceLock::new();
        return *OWN.get_or_init(|| private_registry("games-window"));
    }
    LOCAL_MACHINE
}

/// The AMD cards that have a setting.
fn amd_cards() -> Vec<amd::Card> {
    #[cfg(debug_assertions)]
    if made_up().is_some() {
        return vec![amd::made_up(registry(), "0001", 0x67df, "Radeon RX 580 Series", r"PCI\VEN_1002&DEV_67DF&REV_E7")];
    }
    amd::cards()
}

fn read_card(nvidia: Option<u32>) -> Option<Card> {
    #[cfg(debug_assertions)]
    if let Some(kind) = made_up() {
        let old = kind == "--amd-old";
        let sam = if MADE_OFF.load(Ordering::Relaxed) { games::radeon::Sam::Off } else { games::radeon::Sam::On };
        let mut amd = Radeon::read(registry(), if old { 0x67df } else { 0x73df }, &amd_cards());
        amd.sam = amd.sam.or((!old).then_some(sam));
        return Some(Card {
            name: if old { "Radeon RX 580 Series" } else { "AMD Radeon RX 6700 XT" }.into(),
            id: if old { "1002:67df" } else { "1002:73df" }.into(),
            memory: if old { 8192 } else { 12272 },
            window: if kind == "--amd-closed" { 256 } else if old { 8192 } else { 16384 },
            driver: "26.9.2".into(),
            amd: Some(amd),
        });
    }
    card::read(nvidia)
}

/// Looks again how the AMD card is set: the person turns it in AMD Software, beside this window.
fn check_amd() {
    if radeon().is_none() || app(|a| a.looking.get()) {
        return;
    }
    let h = window() as isize;
    std::thread::spawn(move || {
        let card = Box::new(read_card(None));
        unsafe { PostMessageW(h as HWND, CHECKED, 0, Box::into_raw(card) as isize) };
    });
}

fn checked(card: Option<Card>) {
    let Some(card) = card.filter(|c| c.amd.is_some()) else { return };
    if radeon().is_none() || app(|a| a.card.borrow().as_ref() == Some(&card)) {
        return;
    }
    say(ABOUT, &report::about(Some(&card)));
    app(|a| {
        for r in a.rows.borrow_mut().iter_mut() {
            r.state = all_alike(&card);
        }
        *a.card.borrow_mut() = Some(card);
    });
    fill(None);
    buttons();
}

/// Opens AMD Software, or turns the setting that the older cards have.
fn turn_amd(way: Way) {
    let Way::Setting(state) = way else { return open_amd_software() };
    let (cards, on) = (amd_cards(), state != amd::State::On);
    // "No" is what the Enter key takes.
    if ask(&amd::question(&amd::names(&cards), on, "this program"), 4 | 0x100 | 0x20) != 6 {
        return;
    }
    match amd::switch(registry(), &cards, on) {
        Ok(()) => ask(&amd::done(on, "this program"), 0x40),
        Err(e) => ask(&format!("It did not work.\n\n{e}"), 0x10),
    };
    checked(read_card(None));
}

fn open_amd_software() {
    #[cfg(debug_assertions)]
    if made_up().is_some() {
        MADE_OFF.fetch_xor(true, Ordering::Relaxed);
        return checked(read_card(None));
    }
    let program = folder(PROGRAMS).map(|p| Path::new(&p).join(r"AMD\CNext\CNext\RadeonSoftware.exe")).filter(|p| p.exists());
    // Explorer starts it as the person, and not as administrator like this program.
    let explorer = Path::new(&windows_folder()).join("explorer.exe");
    if !program.is_some_and(|p| std::process::Command::new(explorer).arg(p).spawn().is_ok()) {
        ask(
            "AMD Software was not found where it usually is. Right-click the desktop and pick AMD Software there, or install AMD's driver \
             with it.\n\nThe switch is under Performance, Tuning: Smart Access Memory.",
            0x40,
        );
    }
}

fn card_window() -> u64 {
    app(|a| a.card.borrow().as_ref().map_or(0, |c| c.window))
}

/// All of the card's window, in bytes.
fn whole() -> u64 {
    app(|a| a.card.borrow().as_ref().map_or(0, |c| c.all()))
}

fn detail(i: usize) -> Option<(String, String, Level)> {
    app(|a| {
        let (rows, store) = (a.rows.borrow(), a.store.borrow());
        let r = rows.get(i)?;
        let text = match radeon() {
            Some(amd) => report::detail_amd(amd.way, amd_level(), &store.runs, &r.game.path, card_window()),
            None => report::detail(&r.state, &store.runs, &r.game.path, card_window()),
        };
        Some((r.game.name.clone(), text, r.state.level))
    })
}

/// Fills the list anew; the same row stays picked, or the one of `path`.
fn fill(path: Option<&str>) {
    let picked = send(LIST, 0x188, 0, 0);
    let top = send(LIST, 0x18e, 0, 0);
    send(LIST, 0xb, 0, 0);
    send(LIST, 0x184, 0, 0);
    let n = app(|a| a.rows.borrow().len());
    for i in 0..n {
        if let Some((name, text, level)) = detail(i) {
            let row = if radeon().is_some() { format!("{name}. {text}") } else { format!("{name}. Set to {}. {text}", level.name()) };
            send(LIST, 0x180, 0, wide(&row).as_ptr() as isize);
        }
    }
    let new = path.and_then(|p| app(|a| a.rows.borrow().iter().position(|r| r.game.path.eq_ignore_ascii_case(p))));
    send(LIST, 0x197, top.max(0) as usize, 0);
    send(LIST, 0x186, new.map_or(picked, |n| n as isize) as usize, 0);
    send(LIST, 0xb, 1, 0);
    unsafe { InvalidateRect(control(LIST), null(), 1) };
    if n == 0 && !app(|a| a.looking.get()) {
        say(HINT, "No games were found. Add one: pick its program, the .exe file in the game's folder.");
    } else {
        say(HINT, radeon().map_or(HINT_TEXT, |r| report::hint_amd(r.way)));
    }
}

/// Sets one game, and shows what the driver itself says then, not what was asked for.
fn change(game: &Game, to: Level) -> Result<(), String> {
    let mut d = Nvidia::open()?;
    copy_of_all(&d)?;
    let mut store = app(|a| a.store.borrow().clone());
    let result = switch::set(&mut d, &mut store, &mut keep, &game.path, &game.name, to, whole());
    if result.is_ok() {
        store.note_switch(&file(&game.path).to_lowercase(), now());
        keep(&store)?;
    }
    app(|a| *a.store.borrow_mut() = store);
    result?;
    let state = switch::state(&Nvidia::open()?, &game.path);
    let now = state.level;
    app(|a| {
        // Another game can share NVIDIA's profile with this one.
        for r in a.rows.borrow_mut().iter_mut() {
            if r.game.path == game.path || (r.state.profile.is_some() && r.state.profile == state.profile) {
                r.state = state.clone();
            }
        }
    });
    if now == to { Ok(()) } else { Err("NVIDIA's driver did not take the change.".into()) }
}

fn failed(game: &Game, e: &str) {
    ask(&format!("{} could not be switched.\n\n{e}", game.name), 0x10);
}

fn choose(i: usize, to: Level) {
    let Some((game, is)) = app(|a| a.rows.borrow().get(i).map(|r| (r.game.clone(), r.state.level))) else { return };
    // AMD's driver has no switch for each game, and the list shows none.
    if is == to || app(|a| a.looking.get()) || radeon().is_some() {
        return;
    }
    if guided() {
        ask("\"Find the best\" is switching a game now. Let it finish, or press Stop first.", 0x40);
        return;
    }
    if let Err(e) = change(&game, to) {
        failed(&game, &e);
    }
    fill(None);
    buttons();
}

fn turn_on_all() {
    if let Some(r) = radeon() {
        return turn_amd(r.way);
    }
    if guided() || app(|a| a.looking.get()) {
        return;
    }
    let window = card_window();
    let (games, never, slow) = app(|a| {
        let (rows, store) = (a.rows.borrow(), a.store.borrow());
        let mut games = Vec::new();
        let (mut never, mut slow) = (Vec::new(), Vec::new());
        for r in rows.iter() {
            let worse = report::slower(&store.runs, file(&r.game.path), window);
            if r.state.level == Level::Off && r.state.nvidia.is_some() {
                never.push(r.game.name.clone());
            } else if r.state.level == Level::Off && worse {
                slow.push(r.game.name.clone());
            }
            games.push((r.game.path.clone(), r.game.name.clone(), worse, switch::joins(&r.state, worse)));
        }
        (games, never, slow)
    });
    let n = games.iter().filter(|g| g.3).count();
    let left = |why: &str, names: &[String]| if names.is_empty() { String::new() } else { format!("\n\n{why}: {}.", names.join(", ")) };
    let rest = left("These stay off, NVIDIA keeps them off or you switched them off", &never)
        + &left("These stay off, they were slower with it when you measured them", &slow);
    if n == 0 {
        ask(&format!("There is no game left to turn on.{rest}"), 0x40);
        return;
    }
    let count = |n: usize| if n == 1 { "1 game".into() } else { format!("{n} games") };
    let text = format!(
        "Turn it on for {}?{rest}\n\nIt counts from each game's next start. If one runs worse, set it to Off, or click Undo everything.",
        count(n)
    );
    if ask(&text, 4 | 0x20) != 6 {
        return;
    }
    let mut store = app(|a| a.store.borrow().clone());
    let games: Vec<_> = games.into_iter().map(|g| (g.0, g.1, g.2)).collect();
    let mut done = Vec::new();
    let result = Nvidia::open().and_then(|mut d| {
        copy_of_all(&d)?;
        let (switched, result) = switch::set_all(&mut d, &mut store, &mut keep, &games);
        done = switched;
        result
    });
    let at = now();
    for path in &done {
        store.note_switch(&file(path).to_lowercase(), at);
    }
    let kept = keep(&store);
    app(|a| *a.store.borrow_mut() = store);
    match result.and(kept) {
        Ok(()) => ask(&format!("Done: it is on for {} more. Restart those that are running.", count(done.len())), 0x40),
        Err(e) => ask(&format!("It stopped after {}.\n\n{e}", count(done.len())), 0x10),
    };
    look();
}

fn undo() {
    let n = app(|a| a.store.borrow().changes.len());
    if n == 0 || app(|a| a.looking.get()) {
        return;
    }
    let games = if n == 1 { "1 game".into() } else { format!("{n} games") };
    if ask(&format!("Put NVIDIA's settings back as they were for {games}?\n\nWhat you measured is kept."), 4 | 0x20) != 6 {
        return;
    }
    let mut store = app(|a| a.store.borrow().clone());
    let at = now();
    let files: Vec<String> = app(|a| a.rows.borrow().iter().map(|r| file(&r.game.path).to_lowercase()).collect());
    let result = Nvidia::open().and_then(|mut d| switch::undo(&mut d, &mut store, &mut keep));
    match result {
        Ok(_) => {
            for f in files.iter().filter(|f| app(|a| a.store.borrow().switched.iter().any(|s| s.0 == **f))) {
                store.note_switch(f, at);
            }
            let _ = keep(&store);
            app(|a| *a.store.borrow_mut() = store);
            ask("Done. NVIDIA's settings are as they were.", 0x40);
        }
        Err(e) => {
            ask(&format!("It did not work.\n\n{e}"), 0x10);
        }
    }
    look();
}

/// Puts a game on the list that no store told about.
fn add(path: &str) -> Game {
    let known = app(|a| a.rows.borrow().iter().find(|r| r.game.path.eq_ignore_ascii_case(path)).map(|r| r.game.clone()));
    if let Some(g) = known {
        return g;
    }
    let name = file(path);
    let name = name.get(..name.len().saturating_sub(4)).unwrap_or(name).to_string();
    let game = Game { name, path: path.into() };
    let state = match app(|a| a.card.borrow().as_ref().filter(|c| c.amd.is_some()).map(all_alike)) {
        Some(s) => s,
        None => Nvidia::open().map(|d| switch::state(&d, path)).unwrap_or_default(),
    };
    app(|a| {
        a.store.borrow_mut().added.push(game.clone());
        a.rows.borrow_mut().push(Row { game: game.clone(), state });
        a.rows.borrow_mut().sort_by_key(|r| r.game.name.to_lowercase());
    });
    let _ = keep(&app(|a| a.store.borrow().clone()));
    fill(Some(path));
    game
}

// Measuring.

fn sound(notes: &'static [(u32, u32)]) {
    std::thread::spawn(move || {
        for (hertz, ms) in notes {
            unsafe { Beep(*hertz, *ms) };
        }
    });
}

fn no(text: &str) {
    sound(&[(300, 400)]);
    say(STATUS, text);
}

fn guided() -> bool {
    app(|a| a.guide.borrow().is_some())
}

/// Starts "Find the best" for the picked game, or stops it.
fn find_best() {
    if guided() {
        return stop("Stopped.");
    }
    if app(|a| a.looking.get()) {
        return;
    }
    let i = send(LIST, 0x188, 0, 0);
    let Some((game, start)) = app(|a| a.rows.borrow().get(i as usize).map(|r| (r.game.clone(), r.state.level))) else {
        return say(STATUS, "Pick a game in the list first, then click Find the best.");
    };
    if card_window() <= report::SMALL {
        return say(STATUS, "The big window is not open, so all settings would be the same. Start the PC through Scorpion's Rebar first.");
    }
    let amd = radeon();
    if let Some(r) = amd.filter(|r| r.level().is_none()) {
        return say(STATUS, report::unknown_amd(&r));
    }
    app(|a| {
        // This program cannot turn AMD's switch back, so there is nothing to remember for that.
        if amd.is_none() {
            a.store.borrow_mut().trying = Some((game.clone(), start));
        }
        *a.guide.borrow_mut() = Some(Guide::new(game, start, now().to_string(), amd.is_some()));
    });
    guide_on();
}

/// Sets the game for the next step and tells what to do; at the end, sets it to the best.
fn guide_on() {
    let Some(g) = app(|a| a.guide.borrow().clone()) else { return };
    if g.amd {
        app(|a| {
            // The switch is turned after this measurement, so the game has to be started anew after it.
            if g.runs.iter().any(|r| r.is_some()) {
                a.store.borrow_mut().note_switch(&file(&g.game.path).to_lowercase(), now());
            }
            if g.next().is_none() {
                *a.guide.borrow_mut() = None;
            }
        });
        let _ = keep(&app(|a| a.store.borrow().clone()));
        fill(Some(&g.game.path));
        buttons();
        return say(STATUS, &g.text());
    }
    let to = g.next().unwrap_or_else(|| g.best());
    let is = app(|a| a.rows.borrow().iter().find(|r| r.game.path == g.game.path).map(|r| r.state.level));
    let result = match is == Some(to) {
        true => keep(&app(|a| a.store.borrow().clone())),
        false => change(&g.game, to),
    };
    if let Err(e) = result {
        failed(&g.game, &e);
        return stop("Stopped.");
    }
    if g.next().is_none() {
        finished();
    }
    fill(Some(&g.game.path));
    buttons();
    say(STATUS, &g.text());
}

fn finished() {
    app(|a| {
        *a.guide.borrow_mut() = None;
        a.store.borrow_mut().trying = None;
    });
    let _ = keep(&app(|a| a.store.borrow().clone()));
}

/// Ends "Find the best" early: the game gets back what it had.
fn stop(why: &str) {
    CANCEL.store(true, Ordering::Relaxed);
    match app(|a| a.guide.borrow_mut().take()) {
        Some(g) if g.amd => say(STATUS, &g.stopped(why, amd_level())),
        _ => put_back(why),
    }
    buttons();
}

/// The PC or this program stopped in the middle of "Find the best" the last time.
fn interrupted() {
    if !guided() && !app(|a| a.rows.borrow().is_empty()) && radeon().is_none() {
        put_back("\"Find the best\" was interrupted the last time.");
    }
}

fn put_back(why: &str) {
    let Some((game, to)) = app(|a| a.store.borrow().trying.clone()) else { return };
    let is = app(|a| a.rows.borrow().iter().find(|r| r.game.path == game.path).map(|r| r.state.level));
    if is != Some(to) && let Err(e) = change(&game, to) {
        return failed(&game, &e);
    }
    finished();
    fill(None);
    say(STATUS, &format!("{why} {} is back at {}, from its next start.", game.name, to.name()));
}

fn measure(front: Option<Running>) {
    if app(|a| a.measuring.get()) {
        return;
    }
    let Some(program) = front.filter(|p| p.pid != std::process::id()) else {
        return no("Press Ctrl+Alt+B while the game is in front, not this window.");
    };
    let windows = windows_folder().to_lowercase();
    if program.path.to_lowercase().starts_with(&windows) {
        return no("That was a part of Windows, not a game. Click into the game, then press Ctrl+Alt+B.");
    }
    let game = add(&program.path);
    if let Some(g) = app(|a| a.guide.borrow().as_ref().map(|g| g.game.clone()))
        && g.path != game.path
    {
        return no(&format!(
            "That was {0}, but {1} is being measured. If {0} is the game itself, press Stop, pick {0} in the list and click Find the best again.",
            game.name, g.name
        ));
    }
    let amd = radeon().is_some();
    if amd {
        checked(read_card(None));
        let next = app(|a| a.guide.borrow().as_ref().and_then(Guide::next));
        match (amd_level(), next) {
            (None, _) => return no(radeon().as_ref().map_or("", report::unknown_amd)),
            (Some(is), Some(next)) if is != next => {
                return no(&format!(
                    "Smart Access Memory is still {}. Turn it {} in AMD Software first, under Performance, Tuning. Then start the game again.",
                    is.name(),
                    next.name()
                ));
            }
            _ => (),
        }
    }
    let key = file(&game.path).to_lowercase();
    // It reads its setting when it starts.
    if app(|a| a.store.borrow().switched.iter().any(|s| s.0 == key && s.1 > program.started)) {
        let why = if amd { "has been running since before" } else { "was switched while it was running, so it still has the old setting" };
        return no(&format!("{} {why}. Close it, start it again, then press Ctrl+Alt+B.", game.name));
    }
    let level = if amd { amd_level() } else { Nvidia::open().ok().map(|d| switch::state(&d, &game.path).level) };
    let Some(level) = level else {
        return no("NVIDIA's driver does not answer.");
    };
    if app(|a| a.guide.borrow().as_ref().is_some_and(|g| g.next() != Some(level))) {
        return no(&format!("Another program changed NVIDIA's setting for {}. Press Stop and start again.", game.name));
    }
    app(|a| a.measuring.set(true));
    say(STATUS, &format!("Measuring {} for {SECONDS} seconds, {}. Leave the game in front...", game.name, report::set_to(radeon().map(|r| r.way), level)));
    CANCEL.store(false, Ordering::Relaxed);
    let h = window() as isize;
    std::thread::spawn(move || {
        unsafe { Beep(900, 200) };
        let result = fps::measure(program.pid, Duration::from_secs(SECONDS), &CANCEL);
        #[cfg(debug_assertions)]
        let result = if made_up().is_some() { made_up_frames(level) } else { result };
        // A game that was closed meanwhile was not measured.
        let gone = sys::running(program.pid).is_none_or(|p| p.started != program.started);
        let result = if gone { Err("The game was closed before the minute was over.".into()) } else { result };
        let m = Box::new(Measured { game, level, result });
        unsafe { PostMessageW(h as HWND, MEASURED, 0, Box::into_raw(m) as isize) };
    });
}

fn measured(m: Measured) {
    app(|a| a.measuring.set(false));
    // "Stop" was pressed: it has said so already.
    if CANCEL.load(Ordering::Relaxed) {
        return;
    }
    let r = match m.result {
        Ok(r) => r,
        Err(e) => return no(&format!("{} was not measured. {e} Press Ctrl+Alt+B to try again.", m.game.name)),
    };
    sound(&[(900, 150), (1300, 300)]);
    let run = Run {
        game: m.game.name.clone(),
        file: file(&m.game.path).into(),
        level: m.level,
        window: card_window(),
        fps: r.average,
        low: r.low,
        seconds: r.seconds,
        when: clock(),
        series: app(|a| a.guide.borrow().as_ref().map(|g| g.series.clone())).unwrap_or_default(),
    };
    app(|a| a.store.borrow_mut().runs.push(run));
    if guided() {
        app(|a| a.guide.borrow_mut().as_mut().unwrap().note(m.level, r.average, r.low));
        return guide_on();
    }
    let kept = keep(&app(|a| a.store.borrow().clone()));
    say(
        STATUS,
        &format!(
            "{}: {:.1} fps {}, {:.1} in the slowest 1%.{} {}",
            m.game.name,
            r.average,
            report::set_to(radeon().map(|r| r.way), m.level),
            r.low,
            if kept.is_err() { " (It could not be saved.)" } else { "" },
            match radeon().map(|r| r.way) {
                Some(Way::Setting(_)) => "To compare, turn AMD's setting above, restart the PC, and measure again at the same spot.",
                _ => "To compare the settings, pick it and click Find the best.",
            }
        ),
    );
    fill(Some(&m.game.path));
}

// The results.

fn results() -> String {
    app(|a| {
        let (rows, store, card) = (a.rows.borrow(), a.store.borrow(), a.card.borrow());
        let switched: Vec<(String, String, State)> = rows
            .iter()
            .filter(|r| {
                let f = file(&r.game.path);
                r.state.profile.as_ref().is_some_and(|p| store.changes.iter().any(|c| c.profile == *p))
                    || store.runs.iter().any(|m| m.file.eq_ignore_ascii_case(f))
            })
            .map(|r| (r.game.name.clone(), r.game.path.clone(), r.state.clone()))
            .collect();
        report::log(VERSION, card.as_ref(), &card::pc(), &store, &switched)
    })
}

fn save_results() {
    let save = || {
        let path = Path::new(&folder(DESKTOP)?).join("scorpions-rebar-games.txt");
        std::fs::write(&path, results().replace('\n', "\r\n")).ok()?;
        Some(())
    };
    match save() {
        Some(()) => ask(
            &format!("Saved on the desktop as scorpions-rebar-games.txt.\n\nPlease put it into a new issue at\n{}", report::ISSUES),
            0x40,
        ),
        None => ask("It could not be saved on the desktop. Use Copy instead.", 0x30),
    };
}

// Drawing.

unsafe fn draw_row(d: &DRAWITEMSTRUCT) {
    let s = scale();
    let on = d.state & 1 != 0;
    unsafe {
        let back = GetSysColorBrush(if on { 13 } else { 5 });
        FillRect(d.hdc, &d.rect, back);
        let Some((name, text, level)) = detail(d.item_id as usize) else { return };
        SetBkMode(d.hdc, 1);
        let fonts = app(|a| a.fonts.get());
        let before = SelectObject(d.hdc, fonts[0] as HANDLE);
        let switch = if radeon().is_some() { 0 } else { SWITCH };
        let line = |text: &str, top: i32, colour: u32| {
            SetTextColor(d.hdc, colour);
            let right = d.rect.right - s(switch + 24);
            let mut r = RECT { left: d.rect.left + s(8), top: d.rect.top + s(top), right, bottom: d.rect.bottom };
            // One line, cut with "..." where it is too long, "&" as it is.
            DrawTextW(d.hdc, wide(text).as_ptr(), -1, &mut r, 0x20 | 0x8000 | 0x800);
        };
        line(&name, 4, GetSysColor(if on { 14 } else { 8 }));
        line(&text, 23, if on { GetSysColor(14) } else { 0x60_60_60 });
        let (right, top) = (d.rect.right - s(12), d.rect.top + s((ROW - 24) / 2));
        let whole = RECT { left: right - s(SWITCH), top, right, bottom: top + s(24) };
        if switch != 0 {
            draw_choice(d.hdc, whole, level as i32, LEVELS.len() as i32, back);
        }
        for l in LEVELS.into_iter().filter(|_| switch != 0) {
            let part = whole.left + s(PLACE) * l as i32;
            SetTextColor(d.hdc, if l == level { 0xff_ff_ff } else { 0x50_50_50 });
            // In the middle, both ways.
            let mut r = RECT { left: part, right: part + s(PLACE), ..whole };
            DrawTextW(d.hdc, wide(l.name()).as_ptr(), -1, &mut r, 0x1 | 0x4 | 0x20);
        }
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
        line("Scorpion's Rebar", 14, fonts[2], 0xff_ff_ff);
        line(concat!("Games ", env!("CARGO_PKG_VERSION"), "   -   Resizable BAR for your games, and what it does"), 48, fonts[0], 0xc0_c0_c0);
        EndPaint(h, &p);
    }
}

/// For the list's switch, instead of one of `LEVELS`.
const LESS: isize = 0x10;
const MORE: isize = 0x11;
const NEXT: isize = 0x12;

/// A click on a row's switch, the space bar (the next one), or the left and right keys.
unsafe extern "system" fn list_procedure(h: HWND, message: u32, w: WPARAM, l: LPARAM, _: usize, _: usize) -> LRESULT {
    unsafe {
        let picked = |to: isize| {
            let i = SendMessageW(h, 0x188, 0, 0);
            if i >= 0 {
                PostMessageW(window(), WM_COMMAND, LIST | 0x100_0000, i << 8 | to);
            }
        };
        // The list itself would take them for up and down.
        if message == WM_KEYDOWN && (w == 0x25 || w == 0x27) {
            picked(if w == 0x25 { LESS } else { MORE });
            return 0;
        }
        let r = DefSubclassProc(h, message, w, l);
        match message {
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                let mut area = RECT::default();
                GetClientRect(h, &mut area);
                let x = l as u16 as i16 as i32;
                let hit = SendMessageW(h, 0x1a9, 0, l);
                // Above 16 bits: the click was below the last row.
                let s = scale();
                let at = x - (area.right - s(12 + SWITCH));
                if (-s(6)..s(SWITCH + 12)).contains(&at) && hit >> 16 == 0 {
                    let to = (at / s(PLACE)).clamp(0, LEVELS.len() as i32 - 1) as isize;
                    PostMessageW(window(), WM_COMMAND, LIST | 0x100_0000, (hit & 0xffff) << 8 | to);
                }
            }
            WM_KEYDOWN if w == 0x20 => picked(NEXT),
            _ => (),
        }
        r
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
                (CLOSE, 0) => {
                    PostMessageW(h, WM_CLOSE, 0, 0);
                }
                (ADD, 0) => {
                    if let Some(path) = pick_program(h) {
                        add(&path);
                    }
                }
                (ALL, 0) => turn_on_all(),
                (FIND, 0) => find_best(),
                (UNDO, 0) => undo(),
                (RESULTS, 0) => {
                    say(TEXT, &results().replace('\n', "\r\n"));
                    say(COPY, "Copy");
                    page(true);
                    SetFocus(control(COPY));
                }
                (BACK, 0) => {
                    page(false);
                    SetFocus(control(RESULTS));
                }
                (COPY, 0) => {
                    let ok = copy(h, &results().replace('\n', "\r\n"));
                    say(COPY, if ok { "Copied" } else { "Try again" });
                }
                (SAVE, 0) => save_results(),
                // From `list_procedure`.
                (LIST, 0x100) => {
                    let i = l as usize >> 8;
                    let is = detail(i).map_or(0, |d| d.2 as usize);
                    let to = match l & 0xff {
                        LESS => is.saturating_sub(1),
                        MORE => (is + 1).min(LEVELS.len() - 1),
                        NEXT => (is + 1) % LEVELS.len(),
                        n => n as usize,
                    };
                    choose(i, LEVELS[to]);
                }
                _ => (),
            },
            WM_HOTKEY => measure(in_front()),
            #[cfg(debug_assertions)]
            MEASURE_THIS if made_up().is_some() => measure(sys::running(w as u32)),
            WM_DPICHANGED => {
                let r = &*(l as *const RECT);
                SetWindowPos(h, null_mut(), r.left, r.top, r.right - r.left, r.bottom - r.top, 0x14);
                place_controls();
            }
            FOUND => found(*Box::from_raw(l as *mut Found)),
            MEASURED => measured(*Box::from_raw(l as *mut Measured)),
            CHECKED => checked(*Box::from_raw(l as *mut Option<Card>)),
            // This window is in front again.
            WM_ACTIVATE if w & 0xffff != 0 => {
                check_amd();
                return DefWindowProcW(h, message, w, l);
            }
            WM_CLOSE => {
                if guided() {
                    stop("");
                }
                DestroyWindow(h);
            }
            WM_DESTROY => {
                CANCEL.store(true, Ordering::Relaxed);
                fps::stop();
                PostQuitMessage(0);
            }
            _ => return DefWindowProcW(h, message, w, l),
        }
        0
    }
}


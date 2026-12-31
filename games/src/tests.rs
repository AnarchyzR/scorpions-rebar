//! The rules, on a made-up NVIDIA driver, with made-up AMD cards and with the folders of real games.

use crate::amd::{self, State as Setting};
use crate::card::{Card, pick};
use crate::driver::Nvidia;
use crate::find::{attribute, choose, gaming_root, is_helper, tidy, values};
use crate::fps::rate;
use crate::guide::Guide;
use crate::lang::{self, LANGS, Lang};
use crate::last::{self, Last};
use crate::overlay::{self, Pixel};
use crate::radeon::{Radeon, Sam, Way, is_card};
use crate::sleep::Sleeps;
use crate::report::{self, about, best, button_amd, detail, detail_amd, gain, hint_amd, log, measured, measuring_amd, set_to, slower, verdict};
use crate::store::{Before, Change, Game, Run, Store};
use crate::switch::*;
use crate::win::{RECT, font, room};
use std::collections::BTreeMap;

/// The settings as they are on the disk, and the session's own copy until `save`.
#[derive(Clone, Default, Debug, PartialEq)]
struct Profiles {
    /// Profile: its programs, and its settings (value now, NVIDIA's own value).
    list: BTreeMap<String, (Vec<String>, BTreeMap<u32, (u64, Option<u64>)>)>,
}

struct Made {
    version: u32,
    now: Profiles,
    disk: Profiles,
    /// Fails at this call to `write`, `create` or `save`.
    fail: Option<&'static str>,
}

impl Made {
    fn new(version: u32) -> Made {
        let mut p = Profiles::default();
        let mut add = |name: &str, file: &str, set: &[(u32, u64)]| {
            let set = set.iter().map(|&(id, v)| (id, (v, Some(v)))).collect();
            p.list.insert(name.into(), (vec![file.into()], set));
        };
        add("Cyberpunk 2077", "cyberpunk2077.exe", &[(ENABLE, 1), (MODE, 2), (0x1234, 7)]);
        add("Grand Theft Auto V", "gta5.exe", &[(ENABLE, 0), (MODE, 2)]);
        add("RUST", "rustclient.exe", &[(0x1234, 5)]);
        add("Deathloop", "deathloop.exe", &[(ENABLE, 1), (MODE, 0), (SIZE, MORE)]);
        add("Red Dead Redemption 2", "rdr2.exe", &[(ENABLE, 1), (MODE, 2), (SIZE, 1 << 30), (OPTIONS, 1)]);
        add("War Thunder", "aces.exe", &[(MODE, 2), (OPTIONS, 0x80)]);
        add(ALL, "", &[(0x1234, 1)]);
        if version >= NEWER_FROM {
            // NVIDIA's own values of the newer switch: its list, one scrambled, off.
            for (name, v) in [("Cyberpunk 2077", 1), ("Deathloop", 0x2420_8b4f), ("Grand Theft Auto V", 0)] {
                p.list.get_mut(name).unwrap().1.insert(NEWER, (v, Some(v)));
            }
        }
        Made { version, now: p.clone(), disk: p, fail: None }
    }
    fn fails(&self, at: &str) -> Result<(), String> {
        if self.fail == Some(at) { Err(format!("{at} failed")) } else { Ok(()) }
    }
    /// A new session: what was not saved is gone.
    fn again(&mut self) {
        self.now = self.disk.clone();
        self.fail = None;
    }
}

impl Driver for Made {
    fn version(&self) -> u32 {
        self.version
    }
    fn find(&self, path: &str) -> Option<String> {
        let f = file(path).to_lowercase();
        self.now.list.iter().find(|p| p.1.0.contains(&f)).map(|p| p.0.clone())
    }
    fn everyone(&self) -> Option<String> {
        Some(ALL.into())
    }
    fn read(&self, profile: &str, id: u32) -> Option<Value> {
        let own = self.now.list.get(profile)?.1.get(&id);
        let &(now, preset) = own.or_else(|| self.now.list[ALL].1.get(&id))?;
        Some(Value { now, own: own.is_some(), nvidia: preset == Some(now), preset })
    }
    fn settings(&self, profile: &str) -> Option<usize> {
        Some(self.now.list.get(profile)?.1.len())
    }
    fn write(&mut self, profile: &str, id: u32, value: u64) -> Result<(), String> {
        self.fails("write")?;
        let s = &mut self.now.list.get_mut(profile).ok_or("gone")?.1;
        s.entry(id).or_insert((0, None)).0 = value;
        Ok(())
    }
    fn clear(&mut self, profile: &str, id: u32) -> Result<(), String> {
        self.now.list.get_mut(profile).ok_or("gone")?.1.remove(&id).map(|_| ()).ok_or("nothing there".into())
    }
    fn restore(&mut self, profile: &str, id: u32) -> Result<(), String> {
        let v = self.now.list.get_mut(profile).ok_or("gone")?.1.get_mut(&id).ok_or("nothing there")?;
        v.0 = v.1.ok_or("NVIDIA has none")?;
        Ok(())
    }
    fn create(&mut self, profile: &str, path: &str, _: &str) -> Result<(), String> {
        self.fails("create")?;
        let new = (vec![file(path).to_lowercase()], BTreeMap::new());
        if self.now.list.insert(profile.into(), new).is_some() { Err("there already".into()) } else { Ok(()) }
    }
    fn delete(&mut self, profile: &str) -> Result<(), String> {
        self.now.list.remove(profile).map(|_| ()).ok_or("gone".into())
    }
    fn save(&mut self) -> Result<(), String> {
        self.fails("save")?;
        self.disk = self.now.clone();
        Ok(())
    }
}

const ALL: &str = "Base Profile";
const GAMES: [&str; 7] = [
    r"E:\a\Cyberpunk2077.exe",
    r"E:\b\GTA5.exe",
    r"E:\c\RustClient.exe",
    r"E:\d\New Game.exe",
    r"E:\e\Deathloop.exe",
    r"E:\f\RDR2.exe",
    r"E:\g\aces.exe",
];
const DRIVERS: [u32; 2] = [61047, 61656];
const WHOLE: u64 = 8 << 30;

fn switch_it(d: &mut Made, s: &mut Store, path: &str, to: Level) -> Result<(), String> {
    d.again();
    set(d, s, &mut |_| Ok(()), path, "A game", to, WHOLE)
}

#[test]
fn switching_there_and_back_leaves_no_trace() {
    for version in DRIVERS {
        for path in GAMES {
            let mut d = Made::new(version);
            let (first, mut s) = (d.disk.clone(), Store::default());
            let was = state(&d, path).level;
            let others: Vec<Level> = LEVELS.into_iter().filter(|l| *l != was).collect();
            let (a, b, c) = (others[0], others[1], others[2]);
            for way in [vec![a], vec![b], vec![c], vec![a, b, c], vec![c, b, a], vec![b, a, c, a], vec![c, a, b, c]] {
                for to in way {
                    switch_it(&mut d, &mut s, path, to).unwrap();
                    assert_eq!(state(&d, path).level, to, "{path} {version}");
                    assert_eq!(s.changes.len(), 1);
                }
                switch_it(&mut d, &mut s, path, was).unwrap();
                assert_eq!(d.disk, first, "{path} {version}");
                assert!(s.changes.is_empty());
            }
        }
    }
}

#[test]
fn undo_puts_every_game_back_also_after_a_restart() {
    for version in DRIVERS {
        for to in LEVELS {
            let mut d = Made::new(version);
            // Settings the person made with another program stay theirs.
            d.disk.list.get_mut("RUST").unwrap().1.extend([(MODE, (1, None)), (SIZE, (12 << 30, None)), (OPTIONS, (4, None))]);
            let (first, mut s) = (d.disk.clone(), Store::default());
            for path in GAMES {
                switch_it(&mut d, &mut s, path, to).unwrap();
                assert_eq!(state(&d, path).level, to, "{path} {version}");
            }
            let mut s = Store::parse(&s.text());
            d.again();
            assert!(undo(&mut d, &mut s, &mut |_| Ok(())).unwrap() >= 3);
            assert_eq!(d.disk, first);
            assert!(s.changes.is_empty());
        }
    }
}

#[test]
fn the_size_is_all_of_the_window_or_as_it_was() {
    let mut d = Made::new(61047);
    let mut s = Store::default();
    let size = |d: &Made, p: &str| d.read(p, SIZE).map(|v| v.now);
    switch_it(&mut d, &mut s, GAMES[0], Level::Full).unwrap();
    assert_eq!(size(&d, "Cyberpunk 2077"), Some(WHOLE));
    switch_it(&mut d, &mut s, GAMES[2], Level::Full).unwrap();
    switch_it(&mut d, &mut s, GAMES[2], Level::On).unwrap();
    assert_eq!(size(&d, "RUST"), None);
    // NVIDIA's own size for a game comes back, and is "On", not "1.5 GB".
    switch_it(&mut d, &mut s, GAMES[4], Level::Full).unwrap();
    switch_it(&mut d, &mut s, GAMES[4], Level::Off).unwrap();
    assert_eq!(size(&d, "Deathloop"), Some(MORE));
    // Somebody's large one, in the game's profile: "On" is not "Full".
    d.disk.list.get_mut("RUST").unwrap().1.insert(SIZE, (16 << 30, None));
    s.changes.clear();
    switch_it(&mut d, &mut s, GAMES[2], Level::On).unwrap();
    assert_eq!((state(&d, GAMES[2]).level, size(&d, "RUST")), (Level::On, Some(1 << 30)));
    // 1.5 GB brings the option, where the game has none of its own.
    let (mut d, mut s) = (Made::new(61047), Store::default());
    let options = |d: &Made, p: &str| d.read(p, OPTIONS).map(|v| v.now);
    switch_it(&mut d, &mut s, GAMES[2], Level::More).unwrap();
    switch_it(&mut d, &mut s, GAMES[2], Level::On).unwrap();
    assert_eq!((size(&d, "RUST"), options(&d, "RUST")), (None, None));
    for (path, name, option) in [(GAMES[0], "Cyberpunk 2077", 1), (GAMES[4], "Deathloop", 1), (GAMES[6], "War Thunder", 0x80)] {
        switch_it(&mut d, &mut s, path, Level::More).unwrap();
        assert_eq!((size(&d, name), options(&d, name)), (Some(MORE), Some(option)));
        switch_it(&mut d, &mut s, path, Level::On).unwrap();
        assert_eq!(options(&d, name), Some(option).filter(|o| *o != 1));
    }
}

#[test]
fn what_the_tester_set_by_hand_is_seen() {
    // Issue 2: Profile Inspector, "Global Driver Profile", driver 621.47.
    let mut d = Made::new(62147);
    let set = [(ENABLE, 1), (NEWER, 2), (OPTIONS, 1), (SIZE, 0x6000_0000)];
    d.now.list.get_mut(ALL).unwrap().1.extend(set.map(|(id, v)| (id, (v, None))));
    assert_eq!([GAMES[0], GAMES[3]].map(|p| state(&d, p).level), [Level::More; 2]);
    // The same for one game, with this program.
    let (mut one, mut s) = (Made::new(62147), Store::default());
    switch_it(&mut one, &mut s, GAMES[0], Level::More).unwrap();
    for (id, v) in set.into_iter().chain([(MODE, 2)]) {
        assert_eq!(one.read("Cyberpunk 2077", id).map(|v| v.now), Some(v));
    }
}

#[test]
fn settings_for_all_programs_are_seen_and_stay() {
    // As somebody did it with Profile Inspector: on for everything, with a large size.
    for version in DRIVERS {
        let mut d = Made::new(version);
        d.disk.list.get_mut(ALL).unwrap().1.extend([(ENABLE, (1, None)), (MODE, (2, None)), (SIZE, (WHOLE, None))]);
        d.again();
        let (first, mut s) = (d.disk.clone(), Store::default());
        let level = |d: &Made| GAMES.map(|p| state(d, p).level);
        // GTA V has NVIDIA's own "off", Deathloop and Red Dead Redemption 2 NVIDIA's own size.
        assert_eq!(level(&d), [Level::Full, Level::Off, Level::Full, Level::Full, Level::On, Level::On, Level::Full]);
        for to in [Level::Off, Level::On] {
            for path in GAMES {
                switch_it(&mut d, &mut s, path, to).unwrap();
            }
            assert_eq!(level(&d), [to; 7], "{version}");
            assert_eq!(d.disk.list[ALL], first.list[ALL]);
        }
        switch_it(&mut d, &mut s, GAMES[2], Level::Full).unwrap();
        d.again();
        undo(&mut d, &mut s, &mut |_| Ok(())).unwrap();
        assert_eq!(d.disk, first);
    }
}

#[test]
fn notes_from_before_the_size_still_lead_back() {
    let mut d = Made::new(61047);
    let mut s = Store::default();
    let first = d.disk.clone();
    switch_it(&mut d, &mut s, GAMES[2], Level::On).unwrap();
    s.changes[0].before.retain(|b| b.0 != SIZE);
    switch_it(&mut d, &mut s, GAMES[2], Level::Full).unwrap();
    switch_it(&mut d, &mut s, GAMES[2], Level::Off).unwrap();
    assert_eq!((&d.disk, s.changes.len()), (&first, 0));
}

#[test]
fn a_misread_size_in_older_notes_is_not_written_back() {
    // Somebody set all of the window with another program; 1.9.2 with driver 596.49 read an 8, its number of bytes.
    let mut d = Made::new(59649);
    for p in [&mut d.now, &mut d.disk] {
        p.list.get_mut("RUST").unwrap().1.extend([(ENABLE, (1, None)), (SIZE, (8 << 30, None))]);
    }
    let first = d.disk.clone();
    let notes = |size: &str| Store::parse(&format!("Scorpion's Rebar Games 1\nchange\tRUST\t0\tf00ba=o1\tc09d09=-\tf00ff={size}\tf00bb=-\n"));
    for size in ["o8", "n8"] {
        assert!(notes(size).changes[0].before.iter().all(|b| b.0 != SIZE));
        for to in [Level::More, Level::Off, Level::On] {
            // Back by the switch, and back by the undo.
            let (mut d, mut s) = (Made { version: 59649, now: first.clone(), disk: first.clone(), fail: None }, notes(size));
            switch_it(&mut d, &mut s, GAMES[2], to).unwrap();
            assert_ne!(d.disk, first);
            let mut other = (Made { version: 59649, now: d.disk.clone(), disk: d.disk.clone(), fail: None }, s.clone());
            switch_it(&mut d, &mut s, GAMES[2], Level::Full).unwrap();
            assert_eq!((&d.disk, s.changes.len()), (&first, 0), "{to:?}");
            undo(&mut other.0, &mut other.1, &mut |_| Ok(())).unwrap();
            assert_eq!(other.0.disk, first, "{to:?}");
        }
        // Straight back, before anything was changed anew.
        undo(&mut d, &mut notes(size), &mut |_| Ok(())).unwrap();
        assert_eq!(d.disk, first);
    }
    // Any other size stays as noted.
    assert_eq!(notes("o200000000").changes[0].before[2], (SIZE, Before::Own(8 << 30)));
}

#[test]
fn all_at_once_takes_only_the_games_it_may() {
    let mut d = Made::new(61047);
    let (first, mut s) = (d.disk.clone(), Store::default());
    // Switched off against NVIDIA's own choice, and one that was slower with it.
    switch_it(&mut d, &mut s, GAMES[4], Level::Off).unwrap();
    d.again();
    let slow = r"E:\f\Slow.exe";
    let all: Vec<_> = GAMES.iter().chain([&slow]).map(|p| (p.to_string(), file(p).to_string(), *p == slow)).collect();
    assert_eq!(set_all(&mut d, &mut s, &mut |_| Ok(()), &all), (vec![GAMES[2].into(), GAMES[3].into(), GAMES[6].into()], Ok(())));
    let level = |d: &Made| GAMES.map(|p| state(d, p).level);
    assert_eq!(level(&d), [Level::On, Level::Off, Level::On, Level::On, Level::Off, Level::On, Level::On]);
    assert!(d.find(slow).is_none());
    d.again();
    undo(&mut d, &mut s, &mut |_| Ok(())).unwrap();
    assert_eq!(d.disk, first);
    // One fails: those before it are on and noted, nothing else is.
    d.again();
    d.fail = Some("create");
    let (done, r) = set_all(&mut d, &mut s, &mut |_| Ok(()), &all);
    assert_eq!((done, r), (vec![GAMES[2].to_string()], Err("New Game.exe: create failed".into())));
    assert_eq!(s.changes.len(), 1);
}

/// A made-up `nvapi64.dll` with one setting in one profile. Up to 596.49 it knows no numbers of eight bytes, and
/// refuses them as the real one did in issue 12; the newer one refuses the older kind.
mod dll {
    use std::cell::{Cell, RefCell};
    use std::ffi::c_void;

    thread_local! {
        pub static VERSION: Cell<u32> = const { Cell::new(0) };
        pub static STORED: RefCell<Vec<u32>> = const { RefCell::new(Vec::new()) };
    }
    pub const KIND: usize = 1026;
    pub const PRESET: usize = 1030;
    pub const NOW: usize = 2055;
    const ALL: usize = 3080;

    unsafe extern "C" fn version(v: *mut u32, _: *mut u8) -> i32 {
        unsafe { *v = VERSION.get() };
        0
    }
    unsafe extern "C" fn meaning(e: i32, text: *mut u8) -> i32 {
        let t: &[u8] = if e == -104 { b"NVAPI_NOT_SUPPORTED\0" } else { b"NVAPI_ERROR\0" };
        unsafe { text.copy_from(t.as_ptr(), t.len()) };
        0
    }
    unsafe extern "C" fn profile(_: *mut c_void, _: *mut u32, p: *mut *mut c_void) -> i32 {
        unsafe { *p = std::ptr::dangling_mut() };
        0
    }
    unsafe extern "C" fn set(_: *mut c_void, _: *mut c_void, b: *mut u32, _: u32, _: u32) -> i32 {
        let b = unsafe { std::slice::from_raw_parts(b, ALL) };
        assert_eq!(b[0], ALL as u32 * 4 | 1 << 16);
        let unknown = if VERSION.get() < 61000 { 4 } else { 1 };
        if b[KIND] == unknown || VERSION.get() == 1 {
            return -104;
        }
        STORED.set(b.to_vec());
        0
    }
    unsafe extern "C" fn get(_: *mut c_void, _: *mut c_void, id: u32, b: *mut u32, _: *mut u32) -> i32 {
        STORED.with_borrow(|s| {
            if s.get(1025) != Some(&id) {
                return -160;
            }
            unsafe { b.copy_from(s.as_ptr(), ALL) };
            0
        })
    }
    pub unsafe extern "C" fn query(id: u32) -> *const c_void {
        match id {
            0x2926_aaad => version as *const c_void,
            0x6c2d_048c => meaning as *const c_void,
            0x7e4a_9a0b => profile as *const c_void,
            0x8a2c_f5f5 => set as *const c_void,
            0xea99_498d => get as *const c_void,
            _ => std::ptr::null(),
        }
    }
}

#[test]
fn the_size_is_written_as_the_driver_knows_it() {
    let mut d = Nvidia::made(dll::query);
    let stored = |n: usize| dll::STORED.with_borrow(|s| [&s[dll::KIND..=dll::KIND], &s[dll::NOW..dll::NOW + n]].concat());
    for (version, full, more) in [(59649, vec![1, 8, 0, 2], vec![1, 8, 0x6000_0000, 0]), (61047, vec![4, 0, 2, 0], vec![4, 0x6000_0000, 0, 0]), (62147, vec![4, 0, 2, 0], vec![4, 0x6000_0000, 0, 0])] {
        dll::VERSION.set(version);
        for (size, words) in [(8 << 30, full), (MORE, more)] {
            d.write("A game", SIZE, size).unwrap();
            assert_eq!(stored(3), words, "{version}");
            assert_eq!(d.read("A game", SIZE).unwrap().now, size, "{version}");
            // NVIDIA's own value beside it is laid out the same way.
            dll::STORED.with_borrow_mut(|s| {
                s.copy_within(dll::NOW..dll::NOW + 3, dll::PRESET);
                s[dll::PRESET - 1] = 1;
            });
            assert_eq!(d.read("A game", SIZE).unwrap().preset, Some(size), "{version}");
        }
        // All others are of four bytes, on every driver.
        d.write("A game", ENABLE, 1).unwrap();
        assert_eq!((stored(3), d.read("A game", ENABLE).unwrap().now), (vec![0, 1, 0, 0], 1));
    }
    // One that takes neither says so, and which setting it was.
    dll::VERSION.set(1);
    let e = d.write("A game", SIZE, 8 << 30).unwrap_err();
    assert!(e.contains("NVAPI_NOT_SUPPORTED (-104)") && e.contains("0x000f00ff, driver 0.01"), "{e}");
}

#[test]
fn newer_drivers_get_the_newer_switch_too() {
    for (version, newer) in [(61655, None), (61656, Some(2))] {
        let mut d = Made::new(version);
        switch_it(&mut d, &mut Store::default(), GAMES[2], Level::On).unwrap();
        assert_eq!(d.read("RUST", NEWER).map(|v| v.now), newer);
        assert_eq!(d.read("RUST", ENABLE).map(|v| v.now), Some(1));
        assert_eq!(d.read("RUST", MODE).map(|v| v.now), Some(2));
        assert_eq!(d.read("RUST", 0x1234).map(|v| v.now), Some(5));
    }
}

#[test]
fn what_was_there_is_on_the_disk_before_anything_changes() {
    let mut d = Made::new(61047);
    let (first, mut s) = (d.disk.clone(), Store::default());
    // Its notes cannot be written: nothing is changed at all.
    let r = set(&mut d, &mut s, &mut |_| Err("disk full".into()), GAMES[3], "A game", Level::On, WHOLE);
    assert_eq!((r, s.changes.len(), &d.now), (Err("disk full".into()), 0, &first));
    for step in ["create", "write", "save"] {
        d.again();
        d.fail = Some(step);
        let mut notes = Vec::new();
        let r = set(&mut d, &mut s, &mut |s| { notes.push(s.changes.len()); Ok(()) }, GAMES[3], "A game", Level::On, WHOLE);
        assert_eq!(r, Err(format!("{step} failed")));
        assert_eq!((notes, s.changes.len(), &d.disk), (vec![1, 0], 0, &first));
    }
}

#[test]
fn undo_copes_with_a_new_driver_and_with_other_programs() {
    let mut d = Made::new(61047);
    let mut s = Store::default();
    for path in [GAMES[2], GAMES[3]] {
        switch_it(&mut d, &mut s, path, Level::On).unwrap();
    }
    let ours = format!("{OURS}New Game.exe");
    assert!(d.disk.list.contains_key(&ours));
    // Somebody put a setting of their own into our profile: it stays, only ours go.
    d.disk.list.get_mut(&ours).unwrap().1.insert(0x77, (3, None));
    // And a new driver came without the other profile.
    d.disk.list.remove("RUST");
    d.again();
    assert_eq!(undo(&mut d, &mut s, &mut |_| Ok(())), Ok(2));
    assert_eq!(d.disk.list[&ours].1, BTreeMap::from([(0x77, (3, None))]));

    // A profile of ours that is gone is made again, with one note about it.
    switch_it(&mut d, &mut s, r"E:\e\Other.exe", Level::On).unwrap();
    d.disk.list.remove(&format!("{OURS}Other.exe"));
    switch_it(&mut d, &mut s, r"E:\e\Other.exe", Level::On).unwrap();
    assert_eq!(s.changes.len(), 1);
}

#[test]
fn nvidias_own_choice_is_told() {
    let mut d = Made::new(61047);
    let mut s = Store::default();
    let told = |d: &Made| GAMES.map(|p| (state(d, p).level, state(d, p).nvidia));
    let nvidia = [Some(true), Some(false), None, None, Some(true), Some(true), None];
    let levels = [Level::On, Level::Off, Level::Off, Level::Off, Level::On, Level::On, Level::Off];
    assert_eq!(told(&d), std::array::from_fn(|i| (levels[i], nvidia[i])));
    for path in GAMES {
        switch_it(&mut d, &mut s, path, Level::Full).unwrap();
    }
    assert_eq!(told(&d), nvidia.map(|n| (Level::Full, n)));
}

fn run(file: &str, level: Level, window: u64, fps: f64) -> Run {
    Run { game: "A\tgame".into(), file: file.into(), level, window, fps, low: fps / 2.0, seconds: 60.0, when: "2026-12-20 05:10".into(), series: "".into() }
}

#[test]
fn the_notes_survive_and_a_spoiled_line_does_no_harm() {
    let s = Store {
        changes: vec![Change { profile: "RUST".into(), made: false, before: vec![(ENABLE, Before::Nothing), (MODE, Before::Nvidia(2)), (SIZE, Before::Own(8 << 30)), (NEWER, Before::Own(0))] }],
        added: vec![Game { name: "Ünï".into(), path: r"E:\x\y.exe".into() }],
        runs: vec![Run { game: "A game".into(), ..run("y.exe", Level::Full, 8192, 61.5) }, Run { game: "B".into(), series: "77".into(), ..run("z.exe", Level::More, 8192, 9.0) }],
        switched: vec![("y.exe".into(), 133_000_000_000_000_000)],
        trying: Some((Game { name: "T".into(), path: r"E:\t.exe".into() }, Level::On)),
        language: "es".into(),
        declined: "1.9.0".into(),
    };
    assert_eq!(Store::parse(&s.text()), s);
    let spoiled = format!("{}change\trun\ngame\t\nrun\ta\tb\tmaybe\t1\t1\t1\t1\t1\nrun\ta\tb\ton\tx\ty\tz\t1\t2\nswitched\ta\tb\nchange\tX\t1\tzz\tf=é\tf=\n\u{0}\u{1}", s.text());
    let p = Store::parse(&spoiled);
    assert_eq!((p.runs, p.added, p.switched), (s.runs, s.added, s.switched));
    // As the first version of this program wrote it.
    let old = "run\tData Center Tycoon\tAITycoon-Win64-Shipping.exe\ton\t8192\t52.94\t49.12\t60.0\t2026-12-20 16:20\n";
    let p = Store::parse(old);
    assert_eq!((p.runs.len(), p.runs[0].level, p.runs[0].fps, p.runs[0].series.as_str()), (1, Level::On, 52.94, ""));
}

#[test]
fn the_games_program_is_found() {
    let of = |name: &str, home: &str, files: &[(&str, u64)], folders: &[&str]| {
        let files: Vec<(String, u64)> = files.iter().map(|f| (f.0.to_string(), f.1)).collect();
        let folders: Vec<String> = folders.iter().map(|f| f.to_string()).collect();
        choose(name, home, &files, &folders).map(|i| files[i].0.clone()).unwrap_or_default()
    };
    // Sizes and names as they are in the real games' folders.
    let rust = [("Rust.exe", 3_800_000), ("RustClient.exe", 650_000), ("UnityCrashHandler64.exe", 1_100_000)];
    assert_eq!(of("Rust", "Rust", &rust, &["RustClient_Data"]), "RustClient.exe");
    let tycoon = [("AITycoon.exe", 200_000), (r"AITycoon\Binaries\Win64\AITycoon-Win64-Shipping.exe", 170_000_000)];
    assert_eq!(of("Data Center Tycoon", "DataCenter Tycoon", &tycoon, &["AITycoon"]), tycoon[1].0);
    let se2 = [
        (r"Game2\SpaceEngineers2.exe", 265_560),
        (r"Game2\fmodcli\QtWebEngineProcess.exe", 677_720),
        (r"Game2\VRage.ContentPipeline.Builder.exe", 166_744),
        (r"redist\dotnet-runtime-9.0-latest.exe", 60_732_976),
    ];
    assert_eq!(of("Space Engineers 2", "SpaceEngineers2", &se2, &["Game2"]), se2[0].0);
    let gta = [
        ("GTA5.exe", 47_467_128),
        ("GTA5_BE.exe", 1_473_144),
        ("GTAVLauncher.exe", 572_536),
        ("PlayGTAV.exe", 572_536),
        (r"BattlEye\BEService_x64.exe", 17_800_000),
        ("uninstall.exe", 1_023_608),
    ];
    assert_eq!(of("Grand Theft Auto V", "Grand Theft Auto V Legacy", &gta, &["BattlEye"]), "GTA5.exe");
    assert_eq!(of("Tool only", "x", &[("setup.exe", 5_000_000)], &[]), "");
    assert!(is_helper(r"Engine\Extras\Redist\en-us\UEPrereqSetup_x64.exe") && !is_helper(r"bin\x64\Cyberpunk2077.exe"));
}

#[test]
fn the_stores_lists_are_read() {
    let vdf = "\"libraryfolders\"\n{\n\t\"1\"\n\t{\n\t\t\"path\"\t\t\"E:\\\\SteamLibrary\"\n\t\t\"pathology\"\t\t\"no\"\n";
    assert_eq!(values(vdf, "path"), [r"E:\SteamLibrary"]);
    let epic = "{\n\t\"DisplayName\": \"Fort\\\"nite\",\n\t\"LaunchExecutable\": \"\",\n\t\"bIsApplication\": true\n}";
    assert_eq!(values(epic, "DisplayName"), ["Fort\"nite"]);
    assert_eq!(values(epic, "LaunchExecutable"), [""]);
    assert!(values(epic, "bIsApplication").is_empty());
    let root: Vec<u8> = b"RGBX\x01\0\0\0".iter().copied().chain("XboxGames\0".encode_utf16().flat_map(u16::to_le_bytes)).collect();
    assert_eq!(gaming_root(&root).as_deref(), Some("XboxGames"));
    assert_eq!((gaming_root(b"RGBX"), gaming_root(b"MZ")), (None, None));
    let xml = "<Game><ExecutableList>\n<Executable Id=\"Game\" Name=\"Clover Pit.exe\" /></ExecutableList></Game>";
    assert_eq!(attribute(xml, "Executable", "Name").as_deref(), Some("Clover Pit.exe"));
    assert_eq!(attribute("<Game/>", "Executable", "Name"), None);
    let g = |n: &str, p: &str| Game { name: n.into(), path: p.into() };
    let all = tidy(vec![g("b", "E:/x/B.exe"), g("a", r"E:\a.exe"), g("B again", r"e:\X\b.exe"), g(" ", "c")]);
    assert_eq!(all, [g("a", r"E:\a.exe"), g("b", r"E:\x\B.exe")]);
}

#[test]
fn the_frame_rate_is_right() {
    // 100 frames a second for 10 s, and ten frames that took 100 ms.
    let mut t = vec![0i64];
    for i in 0..1000 {
        t.push(t[i] + if i % 100 == 50 { 100_000 } else { 10_000 });
    }
    let r = rate(&t, 1_000_000).unwrap();
    assert!((r.average - 1000.0 / 10.9).abs() < 0.01 && (r.low - 10.0).abs() < 0.001 && r.frames == 1001);
    assert_eq!(rate(&t[..15], 1_000_000), None);
    assert_eq!(rate(&[5; 100], 1_000_000), None);
    assert_eq!(rate(&[], 1_000_000), None);
}

#[test]
fn the_best_is_found() {
    use Level::{Full, More, Off, On};
    let of = |start: Level, runs: &[(f64, f64)]| {
        let mut g = Guide::new(Game { name: "A game".into(), path: "a.exe".into() }, start, "1".into(), false);
        for (l, r) in LEVELS.into_iter().zip(runs) {
            assert_eq!(g.next(), Some(l));
            let step = format!("Step {} of 4, {}.", l as usize + 1, l.name());
            assert!(g.text().contains(&step), "{}", g.text());
            g.note(l, r.0, r.1);
        }
        assert_eq!(g.next(), None);
        (g.best(), g.text())
    };
    let (best, text) = of(Off, &[(52.0, 40.0), (57.2, 44.0), (60.1, 45.0), (64.0, 47.0)]);
    let wanted = "A game: Off 52, On 57, 1.5 GB 60, Full 64 fps. Best: Full, +23%, 1% lows +18%. It is now set to Full, from its next start.";
    assert_eq!((best, text.as_str()), (Full, wanted));
    // As the tester had it: on already, faster with 1.5 GB, and no faster with all of it.
    assert_eq!(of(On, &[(80.0, 60.0), (86.0, 60.0), (101.0, 70.0), (101.5, 70.0)]).0, More);
    assert_eq!(of(On, &[(80.0, 60.0), (86.0, 60.0), (101.0, 70.0), (90.0, 70.0)]).0, More);
    // Our first Dead Space remake round, RTX 2060 6 GB, 1440p High, DLSS Balanced: as fast, and much
    // smoother. (A second round showed that was the game warming up, not the setting.)
    let dead_space = [(66.20, 29.91), (67.46, 29.27), (67.82, 54.65)];
    let (best, text) = of(On, &[dead_space[0], dead_space[1], dead_space[2], (67.9, 30.0)]);
    assert_eq!(best, More);
    assert!(text.contains("Off 66, On 67, 1.5 GB 68, Full 68 fps. Best: 1.5 GB, 1% lows +83%. It is now set to 1.5 GB"), "{text}");
    assert_eq!(of(On, &[dead_space[0], dead_space[1], dead_space[2], (71.5, 54.0)]).0, Full);
    // Smoother, but clearly slower, does not count; a little slower and much smoother does.
    assert_eq!(of(On, &[(60.0, 30.0), (60.0, 30.0), (57.0, 50.0), (57.0, 30.0)]).0, On);
    assert_eq!(of(On, &[(60.0, 30.0), (60.0, 30.0), (58.5, 50.0), (58.0, 31.0)]).0, More);
    // Our second Dead Space round, and Full measured after it: 1.5 GB no faster than On, Full 4% faster
    // (and On measured once more after Full, 67.0: so it was not the game settling).
    let (best, text) = of(On, &[(64.92, 54.68), (68.08, 56.40), (68.76, 56.21), (70.79, 55.31)]);
    assert_eq!((best, text.as_str()), (Full, "A game: Off 65, On 68, 1.5 GB 69, Full 71 fps. Best: Full, +9%. It is now set to Full, from its next start."));
    // Where the game had Full and nothing is clearly better, it keeps it.
    assert_eq!(of(Full, &[(80.0, 60.0), (86.0, 60.0), (86.0, 60.0), (86.0, 60.0)]).0, Full);
    // No clear difference: it stays as it was. Two that are as fast: the smaller change.
    let (best, text) = of(On, &[(52.0, 40.0), (52.5, 41.0), (51.8, 39.0), (52.2, 40.0)]);
    assert_eq!((best, text.as_str()), (On, "A game: Off 52, On 52, 1.5 GB 52, Full 52 fps. About the same. It goes back to On, from its next start."));
    assert_eq!(of(Off, &[(52.0, 40.0), (57.2, 44.0), (57.5, 44.0), (57.0, 44.0)]).0, On);
    // Slower with it, though NVIDIA has it on.
    let (best, text) = of(On, &[(60.0, 50.0), (55.0, 45.0), (50.0, 45.0), (50.0, 45.0)]);
    assert!(best == Off && text.contains("Best: Off. It is now set to Off"), "{text}");
    // Faster, but it stutters.
    assert_eq!(of(Off, &[(60.0, 50.0), (66.0, 30.0), (63.0, 50.0), (62.0, 50.0)]).0, More);
    assert_eq!(of(Off, &[(60.0, 50.0), (66.0, 30.0), (50.0, 50.0), (50.0, 50.0)]).0, Off);
}

#[test]
fn only_measurements_of_one_spot_are_compared() {
    let s = |series: &str, level, fps| Run { series: series.into(), ..run("y.exe", level, 8192, fps) };
    let fps = |runs: &[Run]| measured(runs, "Y.EXE", 8192).map(|a| a.map(|a| a.fps));
    let mut runs = vec![s("", Level::Off, 50.0), s("", Level::On, 60.0), s("1", Level::Off, 100.0)];
    // One that was stopped after its first measurement compares nothing.
    assert_eq!(fps(&runs), [Some(50.0), Some(60.0), None, None]);
    assert!(!slower(&runs, "y.exe", 8192));
    runs.extend([s("1", Level::On, 90.0), s("1", Level::Full, 80.0), run("y.exe", Level::On, 256, 1.0), run("z.exe", Level::On, 8192, 1.0)]);
    assert_eq!(fps(&runs), [Some(100.0), Some(90.0), None, Some(80.0)]);
    assert!(slower(&runs, "y.exe", 8192));
    // A single one, later, at the old spot.
    runs.push(s("", Level::Off, 52.0));
    assert_eq!(fps(&runs), [Some(51.0), Some(60.0), None, None]);
    assert_eq!(fps(&[]), [None; 4]);
}

#[test]
fn the_results_say_what_was_measured_and_nothing_private() {
    use Level::{Full, Off, On};
    let runs = vec![run("y.exe", Off, 8192, 50.0), run("Y.exe", Off, 8192, 54.0), run("y.exe", On, 8192, 57.2), run("y.exe", On, 256, 10.0)];
    let m = measured(&runs, "y.exe", 8192);
    let (off, on) = (m[0].unwrap(), m[1].unwrap());
    assert_eq!((off.fps, off.runs, on.fps, m[2]), (52.0, 2, 57.2, None));
    assert!((gain(off, on) - 10.0).abs() < 1e-9);
    assert_eq!((best(&m, Off), best(&m, On), best(&m, Full)), (On, On, Full));

    let s = State { profile: Some("X".into()), level: On, nvidia: None };
    for level in LEVELS {
        assert_eq!(verdict(&m, level), "Off 52, On 57 fps. Best: On, +10%, 1% lows +10%.");
    }
    assert_eq!(detail(&s, &runs, r"E:\secret\y.exe", 8192), "Off 52, On 57 fps. Best: On, +10%, 1% lows +10%.");
    assert_eq!(detail(&s, &[], r"E:\secret\y.exe", 8192), "On. Not measured yet.");
    assert_eq!(detail(&s, &runs[..1], "y.exe", 8192), "Off 50 fps. \"Find the best\" measures the others too.");
    let card = Card { name: "NVIDIA GeForce RTX 2060".into(), id: "10de:1e89".into(), memory: 6144, window: 8192, driver: "610.47".into(), amd: None };
    assert_eq!((card.all(), Card { window: 256, ..card.clone() }.all()), (WHOLE, WHOLE));
    let mut runs = runs;
    runs.extend([Off, On, Full].map(|l| Run { series: "1".into(), ..run("y.exe", l, 8192, 40.0 + 4.0 * (l != Off) as u8 as f64 + 4.0 * (l == Full) as u8 as f64) }));
    let store = Store { runs, ..Store::default() };
    let t = log("1.2.0", Some(&card), &[("CPU", "Some CPU".into())], &store, &[("My game".into(), r"E:\secret\y.exe".into(), s.clone()), ("Library".into(), r"E:\w.exe".into(), s)]);
    for part in [
        "(10de:1e89), 6 GB of memory",
        "Window:  8 GB, open",
        "Driver:  610.47",
        "My game (y.exe)",
        "Now on.",
        "  FULL      48.0 fps",
        "On against Off with the 8 GB window: +10.0% fps, +10.0% in the slowest 1% (1 and 2 runs)",
        "Switched, but not measured: 1\n",
        "Full against Off with the 8 GB window: +20.0% fps",
    ] {
        assert!(t.contains(part), "{part} is not in:\n{t}");
    }
    assert!(!t.contains("secret") && !t.contains("Library") && !t.contains(r"E:\"));
    assert!(about(Some(&card), false, None, None).contains("open, 8 GB"));
    // Woken up by Fast Startup, Windows can have the small window again: said only where it is small.
    assert!(!about(Some(&card), true, None, None).contains("Restart"));
    let closed = Card { window: 256, ..card };
    assert!(about(Some(&closed), true, None, None).contains("click Restart, not Shut down"));
    assert!(about(Some(&closed), false, None, None).contains("NOT open") && !about(Some(&closed), false, None, None).contains("Restart"));
    assert!(about(None, false, None, None).contains("No NVIDIA, AMD or Intel Arc card"));
}

/// 1.6.0 could not see the newer switch, and noted "nothing" for it where NVIDIA has a value: going back
/// leaves NVIDIA's value there.
#[test]
fn notes_that_missed_nvidias_value_do_not_take_it_away() {
    for path in GAMES {
        for to in [Level::On, Level::Full, Level::Off] {
            let mut d = Made::new(61656);
            let (first, mut s) = (d.disk.clone(), Store::default());
            let was = state(&d, path).level;
            if was == to {
                continue;
            }
            switch_it(&mut d, &mut s, path, to).unwrap();
            for b in &mut s.changes[0].before {
                if b.0 == NEWER {
                    b.1 = Before::Nothing;
                }
            }
            d.again();
            assert_eq!(undo(&mut d, &mut s, &mut |_| Ok(())), Ok(1));
            assert_eq!(d.disk, first, "{path} {to:?}");
        }
    }
}

// AMD's cards.

fn amd_card(id: &str, memory: u64, window: u64, amd: Radeon) -> Card {
    Card { name: "AMD Radeon".into(), id: id.into(), memory, window, driver: "26.9.2".into(), amd: Some(amd) }
}

#[test]
fn an_amd_card_is_found_and_nvidias_goes_first() {
    let card = |id: &str, memory, window| Card { name: id.into(), id: id.into(), memory, window, driver: String::new(), amd: None };
    let (n, small_n) = (card("10de:1e89", 6144, 8192), card("10de:1f08", 6144, 256));
    let (a, small_a) = (card("1002:73df", 12272, 16384), card("1002:73df", 12272, 256));
    let id = |cards: &[&Card], nvidia| pick(cards.iter().map(|c| (*c).clone()).collect(), nvidia).map(|c| c.id);
    let is = |s: &str| Some(s.to_string());
    assert_eq!((id(&[&n], true), id(&[&a], false), id(&[], true)), (is("10de:1e89"), is("1002:73df"), None));
    // Both: NVIDIA's, unless only AMD's has its window, or NVIDIA's driver does not answer.
    assert_eq!((id(&[&a, &n], true), id(&[&small_a, &small_n], true)), (is("10de:1e89"), is("10de:1f08")));
    assert_eq!((id(&[&small_n, &a], true), id(&[&n, &a], false), id(&[&n], false)), (is("1002:73df"), is("1002:73df"), None));
    // Two of one maker: the one with more memory, as before.
    assert_eq!(id(&[&card("10de:1", 8192, 256), &n], true), is("10de:1"));
    // RX 580, Vega, RX 6700 XT, RX 9070; and what is inside processors.
    assert!([0x67df, 0x687f, 0x66af, 0x73df, 0x7550].into_iter().all(is_card));
    assert!(![0x15d8, 0x1638, 0x164e, 0x13c0, 0x150e, 0x9874, 0x1900].into_iter().any(is_card));
}

#[test]
fn what_an_amd_card_has_now_is_only_said_when_it_is_certain() {
    use Setting::{NoDriver, Off, On};
    let r = |way, sam| Radeon { way, sam, waits: false };
    for (radeon, level, words) in [
        (r(Way::Software, Some(Sam::On)), Some(Level::On), "Smart Access Memory is on"),
        (r(Way::Software, Some(Sam::Off)), Some(Level::Off), "Smart Access Memory is OFF"),
        (r(Way::Software, Some(Sam::No)), None, "cannot have Smart Access Memory"),
        (r(Way::Software, None), None, "does not say"),
        // On the older cards the setting counts: AMD Software may say anything about them.
        (r(Way::Setting(On), Some(Sam::No)), Some(Level::On), "setting is on"),
        (r(Way::Setting(Off), None), Some(Level::Off), "setting is OFF"),
        (r(Way::Setting(NoDriver), None), Some(Level::Off), "not installed"),
        (Radeon { waits: true, ..r(Way::Setting(On), None) }, None, "Restart the PC first"),
    ] {
        let c = amd_card("1002:73df", 12272, 16384, radeon);
        let text = about(Some(&c), false, None, None);
        assert_eq!(c.level(), level, "{radeon:?}");
        assert!(text.contains("open, 16 GB") && text.contains(words), "{text}");
        // Without the big window there is nothing to use, whatever is set.
        let closed = Card { window: 256, ..c };
        assert_eq!(closed.level(), Some(Level::Off));
        let text = about(Some(&closed), false, None, None);
        assert!(text.contains("NOT open") && text.contains("no game can use it"), "{text}");
    }
}

#[test]
fn the_best_with_an_amd_card_takes_two_rounds() {
    use Level::{Off, On};
    let guide = |start| Guide::new(Game { name: "A game".into(), path: "a.exe".into() }, start, "1".into(), true);
    let mut g = guide(On);
    assert_eq!(g.next(), Some(On), "as it is now, first");
    assert!(g.text().starts_with("Step 1 of 2, On, as it is now. Start A game"));
    g.note(On, 71.0, 50.0);
    assert_eq!(g.next(), Some(Off));
    assert!(g.text().starts_with("On: 71.0 fps. Step 2 of 2, Off. Close A game.") && g.text().contains("turn Smart Access Memory Off"));
    // Stopped here: this program cannot turn it back, so it says so.
    assert_eq!(g.stopped("Stopped.", Some(On)), "Stopped. Smart Access Memory is On, as before.");
    assert!(g.stopped("Stopped.", Some(Off)).contains("was On before: turn it On again"));
    g.note(Off, 65.0, 50.0);
    assert_eq!((g.next(), g.best()), (None, On));
    let end = "A game: Off 65, On 71 fps. Best: On, +9%. Smart Access Memory is Off now. Turn it On again for this game; it counts for all games.";
    assert_eq!(g.text(), end);
    let mut g = guide(On);
    g.note(On, 60.0, 50.0);
    g.note(Off, 66.0, 52.0);
    assert!(g.best() == Off && g.text().contains("Best: Off.") && g.text().contains("Leave it Off for this game"), "{}", g.text());
    // From off to on.
    let mut g = guide(Off);
    g.note(Off, 60.0, 50.0);
    assert_eq!(g.next(), Some(On));
    g.note(On, 60.5, 50.0);
    assert!(g.best() == Off && g.text().contains("About the same.") && g.text().contains("Turn it Off again"), "{}", g.text());
}

#[test]
fn the_older_amd_cards_compare_across_a_restart() {
    use Level::{Off, On};
    let (way_on, way_off) = (Way::Setting(Setting::On), Way::Setting(Setting::Off));
    let mut runs = Vec::new();
    let detail = |runs: &[Run], way, now| detail_amd(way, Some(now), runs, r"E:\y.exe", 8192);
    assert_eq!(detail(&runs, way_off, Off), "Not measured yet.");
    runs.push(run("y.exe", Off, 8192, 50.0));
    assert_eq!(detail(&runs, way_off, Off), "Off 50 fps. Turn AMD's setting on, restart the PC and measure it again.");
    assert!(detail(&runs[..], Way::Software, Off).contains("\"Find the best\" measures the others too"));
    runs.push(run("y.exe", On, 8192, 55.0));
    assert_eq!(detail(&runs, way_on, On), "Off 50, On 55 fps. Best: On, +10%, 1% lows +10%.");
    // The button does what it says.
    assert_eq!((button_amd(way_on), button_amd(way_off)), (("Turn it off for all games", true), ("Turn it on for all games", true)));
    assert_eq!((button_amd(Way::Software).1, button_amd(Way::Setting(Setting::NoDriver)).1), (true, false));
}

#[test]
fn an_amd_cards_results_do_not_speak_of_nvidia() {
    let radeon = Radeon { way: Way::Software, sam: Some(Sam::On), waits: false };
    let store = Store { runs: vec![run("y.exe", Level::Off, 16384, 50.0), run("y.exe", Level::On, 16384, 55.0)], ..Store::default() };
    let game = ("My game".into(), r"E:\secret\y.exe".into(), State { level: Level::On, ..State::default() });
    let text = |r| log("1.7.0", Some(&amd_card("1002:73df", 12272, 16384, r)), &[], &store, &[game.clone()]);
    let t = text(radeon);
    for part in ["(1002:73df), 12272 MB", "Window:  16 GB, open", "Driver:  26.9.2\n", "AMD:     Smart Access Memory: on\n", "On against Off with the 16 GB window: +10.0% fps"] {
        assert!(t.contains(part), "{part} is not in:\n{t}");
    }
    assert!(!t.contains("NVIDIA") && !t.contains("secret"), "{t}");
    let t = text(Radeon { way: Way::Setting(Setting::On), sam: None, waits: true });
    assert!(t.contains("the driver does not say; the setting is on, from the next restart\n"), "{t}");
    let said = [None, Some(Way::Software), Some(Way::Setting(Setting::On))].map(|w| set_to(w, Level::On));
    assert_eq!(said, ["set to On", "with Smart Access Memory On", "with AMD's setting On"]);
    for way in [Way::Software, Way::Setting(Setting::On)] {
        assert!(!hint_amd(way).contains("NVIDIA") && !measuring_amd(way).contains("NVIDIA"));
    }
}

/// The setup's setting, turned from here: on, back, and what waits for the restart.
#[test]
fn the_older_amd_cards_setting_is_turned_here_too() {
    let root = crate::win::private_registry("games-tests");
    let card = || amd::made_up(root, "0001", 0x67df, "Radeon RX 580 Series", r"PCI\VEN_1002&DEV_67DF&REV_E7");
    let read = || Radeon::read(root, 0x67df, &[card()]);
    assert_eq!((read().way, read().waits, read().level()), (Way::Setting(Setting::Off), false, Some(Level::Off)));
    amd::switch(root, &[card()], true).unwrap();
    assert_eq!((read().way, read().waits, read().level()), (Way::Setting(Setting::On), true, None));
    // A second time around, after the note of the first was taken away.
    amd::switch(root, &[card()], false).unwrap();
    amd::switch(root, &[card()], true).unwrap();
    amd::switch(root, &[card()], false).unwrap();
    assert_eq!((read().way, read().waits), (Way::Setting(Setting::Off), true));
    // A newer card has no such setting, and waits for nothing.
    assert_eq!((Radeon::read(root, 0x73df, &[]).way, Radeon::read(root, 0x73df, &[]).waits), (Way::Software, false));
    for on in [true, false] {
        assert!(amd::question("X", on).contains("next restart") && !amd::question("X", on).contains("setup"));
        assert!(!amd::done(on).contains("setup"));
    }
}

// Intel's cards.

#[test]
fn an_arc_card_has_nothing_to_switch_and_is_compared_across_the_window() {
    use crate::card::known;
    for (id, is) in [
        (r"PCI\VEN_8086&DEV_E20B&SUBSYS_11008086&REV_00\6&1&0&00080008", Some((0x8086, 0xe20b))),
        (r"PCI\VEN_8086&DEV_56a0&SUBSYS_10208086", Some((0x8086, 0x56a0))),
        (r"PCI\VEN_10DE&DEV_1E89&SUBSYS_1", Some((0x10de, 0x1e89))),
        (r"PCI\VEN_1002&DEV_73DF&SUBSYS_1", Some((0x1002, 0x73df))),
        // Graphics inside processors, and what is no card at all.
        (r"PCI\VEN_8086&DEV_3E98&SUBSYS_1", None),
        (r"PCI\VEN_8086&DEV_A780&SUBSYS_1", None),
        (r"PCI\VEN_1002&DEV_1638&SUBSYS_1", None),
        (r"ROOT\BASICDISPLAY\0000", None),
        (r"PCI\VEN_8086&DEV_E2", None),
    ] {
        assert_eq!(known(id), is, "{id}");
    }
    let open = Card { name: "Intel Arc".into(), driver: "32.0.101.6127".into(), ..amd_card("8086:e20b", 12216, 16384, Radeon::ARC) };
    let closed = Card { window: 256, ..open.clone() };
    assert_eq!((open.level(), closed.level()), (Some(Level::On), Some(Level::Off)));
    assert!(about(Some(&open), false, None, None).contains("open, 16 GB") && about(Some(&open), false, None, None).contains("Intel's driver uses it by itself"));
    assert!(about(Some(&closed), false, None, None).contains("NOT open") && about(Some(&closed), false, None, None).contains("no game can use it"));
    assert!(!button_amd(Way::Itself).1);
    let detail = |runs: &[Run], c: &Card| detail_amd(Way::Itself, c.level(), runs, r"E:\y.exe", c.window);
    let mut runs = vec![run("y.exe", Level::On, 16384, 60.0)];
    assert_eq!(detail(&runs, &open), "On 60 fps. Start the PC without the big window and measure it again.");
    runs.push(run("y.exe", Level::Off, 256, 50.0));
    for c in [&open, &closed] {
        assert_eq!(detail(&runs, c), "Off 50, On 60 fps. Best: On, +20%, 1% lows +20%.");
        let store = Store { runs: runs.clone(), ..Store::default() };
        let text = log("1.9.1", Some(c), &[], &store, &[("My game".into(), r"E:\secret\y.exe".into(), State::default())]);
        assert_eq!(text.matches("against").count(), 1, "{text}");
        assert!(text.contains("On against Off with the 16 GB window: +20.0% fps"), "{text}");
        assert!(!["AMD", "NVIDIA", "secret"].iter().any(|w| text.contains(w)), "{text}");
    }
    assert_eq!(detail(&runs[1..], &closed), "Off 50 fps. Start the PC with the big window and measure it again.");
}

// The languages.

/// What people send stays in English, whatever the window speaks: it is read and compared here.
#[test]
fn the_results_are_in_english_in_every_language() {
    let radeon = Radeon { way: Way::Setting(Setting::On), sam: Some(Sam::Off), waits: true };
    let state = State { profile: Some("X".into()), level: Level::On, nvidia: Some(false) };
    let store = Store { runs: vec![run("y.exe", Level::Off, 8192, 50.0), run("y.exe", Level::Full, 8192, 55.0)], ..Store::default() };
    let cards = [None, Some(amd_card("1002:67df", 8192, 8192, radeon)), Some(Card { amd: None, ..amd_card("10de:1e89", 8192, 256, radeon) })];
    let text = || cards.each_ref().map(|c| log("1.8.0", c.as_ref(), &[], &store, &[("G".into(), "y.exe".into(), state.clone())]));
    let english = text();
    for l in LANGS {
        lang::set(l);
        assert_eq!(text(), english, "{}", l.code());
        // The notes too: another language must find them again.
        assert_eq!(Store::parse(&store.text()).text(), store.text());
        assert_eq!(verdict(&measured(&store.runs, "y.exe", 8192), Level::Off).contains("Best: "), l == Lang::English, "{}", l.code());
    }
}

/// Every text has the room it needs in the window.
#[test]
fn the_window_tells_what_came_of_the_last_start() {
    let report = "Scorpion's Rebar 1.9.1\r\nx\r\n\r\nRESULT: 2026-12-31 15:05, the big window is open\r\nstep\r\n";
    assert_eq!(last::result(report).as_deref(), Some("2026-12-31 15:05, the big window is open"));
    // It came back: the last one counts.
    let back = format!("{report}\r\nRESULT: 2026-12-31 15:05, no big window: Windows did not start\r\nlast\r\n");
    let why = last::result(&back).unwrap();
    assert_eq!(why, "2026-12-31 15:05, no big window: Windows did not start");
    // An older version's report, another file of that name, nothing behind it.
    for text in ["Scorpion's Rebar 1.9.0\r\nx\r\n", "RESULT: x\r\n", "", "Scorpion's Rebar 2\r\nRESULT: \r\n"] {
        assert_eq!(last::result(text), None, "{text}");
    }
    let long = last::result(&format!("Scorpion's Rebar 2\nRESULT: \u{7}{}", "x\u{202e}".repeat(500))).unwrap();
    assert_eq!(long, "x".repeat(150));

    let closed = Card { name: "A card".into(), id: String::new(), memory: 8192, window: 256, driver: String::new(), amd: None };
    // Fast Startup only where the report does not say another reason.
    let text = about(Some(&closed), true, Some(&why), None);
    assert!(text.contains("NOT open") && text.contains("Windows did not start") && !text.contains("Restart"), "{text}");
    let text = about(Some(&closed), true, Some("2026-12-31 15:05, the big window is open"), None);
    assert!(text.contains("the big window is open.") && text.contains("click Restart, not Shut down"), "{text}");
    let open = Card { window: 8192, ..closed };
    assert!(!about(Some(&open), true, Some(&why), None).contains("did not start"));
}

#[test]
fn the_window_tells_whether_the_pc_can_sleep() {
    use Sleeps::{No, Try, Yes};
    let report = |sleep: &str, result: &str| format!("Scorpion's Rebar 1.9.1\r\n\r\n== Sleep ==\r\nTU104: {sleep}\r\n\r\nRESULT: 2026-12-31 15:05, {result}\r\n");
    let read = |sleep: &str, result: &str| Last::read(&report(sleep, result), 'D').unwrap();
    let open = "the big window is open";
    let none = read("no table for waking: no note of the setup", open);
    assert_eq!(none, Last { result: format!("2026-12-31 15:05, {open}"), drive: 'D', forgets: true });
    let set = read("a table of 331 bytes sets the card up again when the PC wakes", open);
    let needless = read("no table needed, as far as other tools' users report", open);
    let closed = read("no table for waking: this is a laptop", "no big window: Windows did not start");
    // What Windows has counts for a yes, never the report alone. With two cards, one that forgets is enough.
    for (last, given, says) in [
        (Some(&none), None, Some(No)),
        (Some(&none), Some(Yes), Some(No)),
        (Some(&none), Some(Try), Some(No)),
        (Some(&set), Some(Yes), Some(Yes)),
        (Some(&set), Some(Try), Some(Try)),
        (Some(&set), None, None),
        (Some(&needless), None, None),
        (Some(&closed), None, None),
        (None, Some(Yes), Some(Yes)),
        (None, None, None),
    ] {
        assert_eq!(last::sleeps(last, given), says, "{last:?} {given:?}");
    }
    let card = Card { name: "A card".into(), id: String::new(), memory: 8192, window: 8192, driver: String::new(), amd: None };
    let text = |c: &Card, sleeps| about(Some(c), false, None, sleeps);
    assert!(text(&card, Some(Yes)).ends_with("The PC can sleep: the card is set up again when it wakes."));
    assert!(text(&card, Some(Try)).contains("Sleep should work, but nobody has tried it"));
    assert!(text(&card, Some(No)).contains("Do not let the PC sleep") && !text(&card, None).contains("sleep"));
    let arc = Card { amd: Some(Radeon::ARC), ..Card { name: "Another".into(), id: String::new(), driver: String::new(), ..card } };
    assert_eq!(text(&arc, Some(No)), text(&arc, None));
    let card = Card { amd: None, window: 256, ..arc };
    assert!([Yes, Try, No].iter().all(|s| !text(&card, Some(*s)).to_lowercase().contains("sleep")));
    // This PC: whatever it says, it can be asked.
    println!("SLEEP {:?} table {} {:?}", last::look(), last::table(), crate::sleep::given(last::table()));
}

/// The start program writes what this one looks for.
#[test]
fn both_programs_know_the_same_words() {
    let there = |file: &str, line: String| {
        let text = std::fs::read_to_string(format!("{}/../src/{file}", env!("CARGO_MANIFEST_DIR"))).unwrap();
        assert!(text.contains(&line), "{file}: {line}");
    };
    there("files.rs", format!("pub const REPORT: &str = {:?};", format!(r"\{}", last::REPORT)));
    there("report.rs", format!("pub const RESULT: &str = {:?};", last::RESULT));
    there("report.rs", format!("pub const NONE: &str = {:?};", report::NONE));
    there("wake.rs", format!("pub const NO_TABLE: &str = {:?};", last::NO_TABLE));
}

#[test]
fn the_texts_fit_the_window() {
    let mut wrong = Vec::new();
    for l in LANGS {
        lang::set(l);
        let (plain, bold) = (font(13, 400, l.font()), font(15, 600, l.font()));
        let more = lang::more();
        let mut fits = |what: &str, text: &str, (w, h): (i32, i32)| {
            let needs = room(plain, text, Some(w)).1;
            if needs > h + more {
                wrong.push(format!("{} {what}: {needs} of {}: {text}", l.code(), h + more));
            }
        };
        let ways = [Way::Software, Way::Setting(Setting::On), Way::Setting(Setting::Off), Way::Setting(Setting::NoDriver), Way::Itself];
        let mut amds = vec![None];
        for way in ways {
            for sam in [None, Some(Sam::On), Some(Sam::Off), Some(Sam::No)] {
                amds.extend([false, true].map(|waits| Some(Radeon { way, sam, waits })));
            }
        }
        fits("about", &about(None, false, None, None), report::ABOUT_ROOM);
        for amd in amds {
            for window in [256, 16384] {
                let c = Card { name: "NVIDIA GeForce RTX 2080 Super".into(), id: String::new(), memory: 8192, window, driver: String::new(), amd };
                fits("about", &about(Some(&c), true, None, None), report::ABOUT_ROOM);
                for last in [
                    "2026-12-31 15:05, the big window is open",
                    "2026-12-31 15:05, no big window: the start before was less than 10 minutes ago and may have hung",
                    // The longest that the start program says while the window is closed.
                    "2026-12-31 15:05, no big window: the card's memory access did not go back to how it was; a restart puts it back",
                ] {
                    fits("about", &about(Some(&c), true, Some(last), None), report::ABOUT_ROOM);
                }
                for sleeps in [Sleeps::Yes, Sleeps::Try, Sleeps::No] {
                    fits("about", &about(Some(&c), true, None, Some(sleeps)), report::ABOUT_ROOM);
                }
            }
        }
        fits("hint", report::hint(), report::HINT_ROOM);
        for way in ways {
            fits("hint", hint_amd(way), report::HINT_ROOM);
        }
        // Everything else that is not in a box of its own can stand beside "Find the best".
        let name = "A Game With a Long Name: Part 2";
        for (en, text) in l.texts().iter().filter(|t| !t.0.contains('\n')) {
            fits(en, &lang::fill(text, &[&name, &name, &name]), report::STATUS_ROOM);
        }
        fits("measuring", report::measuring(), report::STATUS_ROOM);
        for (amd, start) in [(false, Level::Off), (false, Level::Full), (true, Level::Off), (true, Level::On)] {
            let mut g = Guide::new(Game { name: name.into(), path: "a.exe".into() }, start, "1".into(), amd);
            loop {
                fits("guide", &g.text(), report::STATUS_ROOM);
                fits("stopped", &g.stopped(lang::text("Stopped."), None), report::STATUS_ROOM);
                let Some(next) = g.next() else { break };
                g.note(next, 100.0 + 10.0 * next as u8 as f64, 100.0 + 30.0 * next as u8 as f64);
            }
        }
        let t = lang::text;
        let mut row = |what: &str, needs: i32, has: i32| {
            if needs > has {
                wrong.push(format!("{} {what}: {needs} of {has}", l.code()));
            }
        };
        let button = |text: &str, least: i32| least.max(room(plain, text, None).0 + 23);
        for level in LEVELS {
            row("switch", room(plain, level.said(), None).0, 50 - 4);
        }
        for all in [t("Turn on for all my games"), button_amd(ways[0]).0, button_amd(ways[1]).0, button_amd(ways[2]).0] {
            row("games", room(bold, t("2.  Your games"), None).0 + 20 + button(all, 180) + button(t("Add a game..."), 110), 740);
        }
        let update = button(&lang::fill(t("Update to {0}"), &[&"1.10.0"]), 0).max(button(&crate::update::progress(100), 0));
        row("update", room(bold, t("1.  The big window"), None).0 + 10 + update, 740);
        row("best", room(bold, t("3.  What is best?"), None).0 + 10 + button(t("Find the best"), 110), 740);
        row("buttons", button(t("Undo everything"), 130) + 10 + button(t("Results to send..."), 140) + 10 + button(t("Close"), 100), 740);
        row("results", button(t("Try again"), 100) + 10 + button(t("Save on the desktop"), 160) + 10 + button(t("Back"), 100), 740);
        row("head", room(bold, t("Results to send"), None).0, 740);
        row("title", room(plain, &lang::fill(t("Games {0}   -   Resizable BAR for your games, and what it does"), &[&"1.10.0"]), None).0, 780 - 98 - 4);
        if !lang::checked(l) {
            row("unchecked", room(plain, &lang::unchecked(), None).0, 780 - 98 - 4);
        }
        // The line of a game with everything in it, beside its switch.
        let each = [152.0, 167.2, 175.1, 187.0].map(|fps| Some(report::Average { fps, low: fps * 0.7, runs: 1 }));
        row("game", room(plain, &verdict(&each, Level::Off), None).0, 740 - 21 - 8 - 200 - 24);
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

// The box over the game.

/// At the top of the game's screen, also where that lies left of the main one.
#[test]
fn the_box_stands_in_its_corner() {
    let (main, left) = (RECT { left: 0, top: 0, right: 1920, bottom: 1080 }, RECT { left: -2560, top: -200, right: 0, bottom: 1240 });
    assert_eq!(overlay::place(main, 224, 18), [1678, 18]);
    assert_eq!(overlay::place(left, 448, 36), [-484, -164]);
}

/// Only the black around the shield goes, not the black in it.
#[test]
fn the_logo_loses_its_ground() {
    // The ground is not quite black everywhere.
    let (black, red) = (0xff10_1010, 0xffff_0000);
    let picture = [
        black, black, black, black, black, //
        black, black, red, black, black, //
        black, red, black, red, black, //
        black, black, red, black, black, //
        black, black, black, black, black,
    ];
    let cut = overlay::cut_out(&picture, 5);
    let there: Vec<usize> = (0..25).filter(|&i| cut[i][3] == 1.0).collect();
    assert_eq!(there, [7, 11, 12, 13, 17]);
    assert_eq!((cut[7], cut[12], cut[0]), ([1.0, 0.0, 0.0, 1.0], [16.0 / 255.0, 16.0 / 255.0, 16.0 / 255.0, 1.0], [0.0; 4]));
}

#[test]
fn the_logo_gets_smaller() {
    let (full, none): (Pixel, Pixel) = ([1.0; 4], [0.0; 4]);
    let half = [full, none, none, none, none, full, none, none, full, full, none, none, full, full, none, none];
    assert_eq!(overlay::smaller(&half, 4, 2), [[0.5; 4], none, full, none]);
    // Sizes that do not fit into each other, as at 125%.
    assert!(overlay::smaller(&[full; 256], 16, 7).iter().all(|p| p.iter().all(|c| (c - 1.0).abs() < 1e-5)));
    // Nothing is cut off at the end.
    let mut corner = [none; 256];
    corner[255] = full;
    assert!(overlay::smaller(&corner, 16, 7)[48][3] > 0.0);
}

/// Windows wants blue in the lowest byte, and how much it covers in the highest.
#[test]
fn the_colours_reach_windows_in_order() {
    let c = overlay::Canvas::new(2, 1).unwrap();
    assert_eq!(c.pixels(), [0, 0]);
    c.put(&[[1.0, 0.5, 0.0, 1.0], [0.0, 0.0, 0.25, 0.5]]);
    assert_eq!(c.pixels(), [0xffff_8000, 0x8000_0040]);
    assert_eq!(overlay::starting(5), "Starting in 5");
}

/// The name is grey, the text below it white; both cover the game as much as their letters do.
#[test]
fn the_name_is_grey_above_a_white_text() {
    let drawn = [0, 0xff_ff_ff, 0xff_ff_ff, 0x33_33_33];
    assert_eq!(overlay::coloured(&drawn, 2), [[0.0; 4], [0.8, 0.8, 0.8, 1.0], [1.0; 4], [0.2; 4]]);
}

/// The letters are white, below them is a shadow, and away from them the game is left as it is.
#[test]
fn only_letters_logo_and_their_shadow_cover_the_game() {
    let (w, h) = (60, 20);
    let mut letters = vec![[0.0; 4]; w * h];
    letters[10 * w + 40] = [1.0; 4];
    let box_ = overlay::together(letters, &[[1.0, 0.0, 0.0, 1.0]; 16], w, 4, 8);
    assert_eq!(box_.len(), w * h);
    assert_eq!(box_[10 * w + 40], [1.0; 4]);
    assert_eq!(box_[8 * w + 8], [1.0, 0.0, 0.0, 1.0]);
    let beside = box_[10 * w + 42];
    assert!(beside[3] > 0.0 && beside[3] < 1.0 && beside[..3] == [0.0; 3], "{beside:?}");
    for (x, y) in [(0, 0), (59, 0), (0, 19), (59, 19), (25, 10), (55, 10)] {
        assert_eq!(box_[y * w + x], [0.0; 4], "{x}, {y}");
    }
}

//! The PC's boot list, on made-up boards.

use super::*;
use crate::boot::*;
use crate::disks::{Spot, spot_in};
use crate::rest::Rest;
use crate::win::fast;

const WINDOWS: &str = "Windows Boot Manager";

fn board() -> MadeUp {
    MadeUp::with(&[(0, WINDOWS), (3, "UEFI: Network"), (0x2001, "ubuntu")])
}

fn spot(number: u8) -> Spot {
    let mut signature = [0; 16];
    signature[0] = number;
    Spot { gpt: false, number: 1, start: 2048, sectors: 58_720_256, signature }
}

fn vars(b: &MadeUp) -> std::collections::BTreeMap<String, Vec<u8>> {
    b.vars.borrow().clone()
}

fn order(b: &MadeUp) -> Vec<u16> {
    b.vars.borrow()["BootOrder"].chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect()
}

fn root(name: &str) -> isize {
    private_registry(&format!("boot-{name}"))
}

/// The notes are gone, and the key they were in.
fn unnoted(root: isize) -> bool {
    Key::open(root, r"SOFTWARE\Scorpions Rebar", false).is_err()
}

fn is_ours(e: &[u8]) -> bool {
    e == entry(&spot(7))
}

#[test]
fn the_entry_is_laid_out_as_the_specification_says() {
    let e = entry(&Spot { gpt: false, number: 1, start: 0x800, sectors: 0x1_2345_6789, signature: [0xde, 0xad, 0xbe, 0xef, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0] });
    let name: Vec<u8> = "Scorpion's Rebar\0".encode_utf16().flat_map(u16::to_le_bytes).collect();
    let file: Vec<u8> = "\\EFI\\BOOT\\BOOTX64.EFI\0".encode_utf16().flat_map(u16::to_le_bytes).collect();
    assert_eq!((name.len(), file.len()), (34, 44));
    let mut want = vec![1, 0, 0, 0, 42 + 48 + 4, 0];
    want.extend(&name);
    want.extend([4, 1, 42, 0, 1, 0, 0, 0, 0, 8, 0, 0, 0, 0, 0, 0, 0x89, 0x67, 0x45, 0x23, 1, 0, 0, 0]);
    want.extend([0xde, 0xad, 0xbe, 0xef, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 1]);
    want.extend([4, 4, 48, 0]);
    want.extend(&file);
    want.extend([0x7f, 0xff, 4, 0]);
    assert_eq!(e, want);
    // On a GPT disk the last two say so.
    assert_eq!(entry(&Spot { gpt: true, ..spot(1) })[6 + 34 + 40..][..2], [2, 2]);
    // The start program knows itself by this name.
    let there = std::fs::read_to_string("../src/files.rs").unwrap();
    assert!(there.contains(&format!("pub const OWN_ENTRY: &str = {NAME:?};")));
}

#[test]
fn a_try_then_every_time_then_out_again() {
    let (b, r) = (board(), root("whole-way"));
    let before = vars(&b);
    let e = entry(&spot(7));
    let here = [e.clone()];
    let state = |open| now(&b, r, &here, open).unwrap();
    assert_eq!(state(true), Now::Out);

    // The try: at the end of the list, and only the next start goes to it.
    try_once(&b, r, &e).unwrap();
    assert_eq!(order(&b), [0, 3, 0x2001, 1]);
    assert_eq!((&b.vars.borrow()["Boot0001"], &b.vars.borrow()["BootNext"]), (&e, &vec![1, 0]));
    assert_eq!(state(true), Now::Waits);
    assert_eq!(b.restart(|_| true), 1);
    assert_eq!(state(true), Now::Worked);
    // It came through, but the big window is not there.
    assert_eq!(state(false), Now::Missed);

    // Every time, also after a restart; everybody else's as before.
    every_time(&b, r, &e).unwrap();
    assert_eq!(order(&b), [1, 0, 3, 0x2001]);
    assert_eq!(state(true), Now::First { through: true });
    for _ in 0..3 {
        assert_eq!(b.restart(|_| true), 1);
        assert_eq!(state(true), Now::First { through: true });
    }
    // Without the stick, Windows starts.
    assert_eq!(b.restart(|e| !is_ours(e)), 0);
    assert_eq!(state(false), Now::First { through: false });
    assert_eq!(now(&b, r, &[], false).unwrap(), Now::Elsewhere);

    // An update of Windows puts Windows first, and adds an entry.
    let windows = b.vars.borrow()["Boot0000"].clone();
    b.vars.borrow_mut().insert("Boot0004".into(), windows);
    b.vars.borrow_mut().insert("BootOrder".into(), vec![4, 0, 0, 0, 1, 0, 3, 0, 1, 0x20]);
    b.restart(|_| true);
    assert_eq!(state(false), Now::Behind);
    every_time(&b, r, &e).unwrap();
    assert_eq!(order(&b), [1, 4, 0, 3, 0x2001]);

    // Out: what the update added stays, and nothing of ours does.
    take_out(&b, r).unwrap();
    assert_eq!(state(true), Now::Out);
    assert!(unnoted(r));
    let mut after = vars(&b);
    assert_eq!(after.remove("BootOrder").unwrap(), [4, 0, 0, 0, 3, 0, 1, 0x20]);
    after.remove("Boot0004").unwrap();
    after.remove("BootCurrent").unwrap();
    assert!(after.iter().all(|(k, v)| before[k] == *v) && after.len() == before.len() - 1, "{after:?}");
}

#[test]
fn a_try_that_hangs_is_over_by_itself() {
    let (b, r) = (board(), root("hangs"));
    let e = entry(&spot(7));
    try_once(&b, r, &e).unwrap();
    // It hangs, and the PC is switched off and on: Windows, as always. The same if the stick was out.
    assert_eq!(b.restart(|_| true), 1);
    assert_eq!(b.restart(|_| true), 0);
    assert_eq!(now(&b, r, &[e.clone()], false).unwrap(), Now::Missed);
    // Somebody started with the big window through the boot menu then: that is not the try.
    assert_eq!(now(&b, r, &[e.clone()], true).unwrap(), Now::Missed);
    take_out(&b, r).unwrap();
    b.vars.borrow_mut().remove("BootCurrent");
    assert_eq!(vars(&b), vars(&board()));
    assert!(unnoted(r));
}

/// Every write can fail in every way. Then all is as before, or, where even that fails, it says so.
#[test]
fn whatever_goes_wrong_the_list_is_as_it_was() {
    let e = entry(&spot(7));
    let r = root("wrong");
    // What each step finds, and does.
    let tried = || {
        let b = board();
        try_once(&b, r, &e).unwrap();
        b.restart(|_| true);
        b
    };
    let first = || {
        let b = tried();
        every_time(&b, r, &e).unwrap();
        b
    };
    let waiting = || {
        let b = board();
        try_once(&b, r, &e).unwrap();
        b
    };
    type Step<'a> = (&'a dyn Fn() -> MadeUp, &'a dyn Fn(&MadeUp) -> Result<(), String>, usize);
    let steps: [Step; 5] = [
        (&board, &|b| try_once(b, r, &e), 3),
        (&tried, &|b| try_once(b, r, &e), 1),
        (&tried, &|b| every_time(b, r, &e), 1),
        (&first, &|b| take_out(b, r), 2),
        (&waiting, &|b| take_out(b, r), 3),
    ];
    for (i, (make, step, writes)) in steps.iter().enumerate() {
        let b = make();
        b.written.borrow_mut().clear();
        step(&b).unwrap();
        assert_eq!(b.written.borrow().len(), *writes, "step {i}: {:?}", b.written.borrow());
        // The entry itself goes last: there it no longer matters.
        let out = i >= 3;
        for n in 0..*writes {
            for t in [Trouble::Refuses, Trouble::Forgets, Trouble::Garbles, Trouble::Lies] {
                let b = make();
                let before = vars(&b);
                b.trouble.set(Some((n, t)));
                let result = step(&b);
                let what = format!("step {i}, write {n}, {t:?}: {result:?}");
                if out && t == Trouble::Garbles && result.is_ok() {
                    // Nothing written is nothing garbled.
                    continue;
                }
                let e = result.expect_err(&what);
                if out && n == writes - 1 {
                    assert!(e.contains("no longer starts with it by itself"), "{what}");
                    assert_eq!(order(&b), [0, 3, 0x2001], "{what}");
                    assert!(!b.vars.borrow().contains_key("BootNext"), "{what}");
                } else {
                    assert_eq!(vars(&b), before, "{what}");
                    assert!(e.ends_with("Everything is as it was."), "{what}");
                }
                // The next one goes through.
                step(&b).unwrap();
            }
        }
        // A board that fails from there on for good: it is said.
        for n in 0..*writes {
            let b = make();
            let before = vars(&b);
            b.all.set(true);
            b.trouble.set(Some((n, Trouble::Refuses)));
            let e = step(&b).unwrap_err();
            if vars(&b) == before {
                assert!(e.ends_with("Everything is as it was."), "{e}");
            } else {
                assert!(e.contains("Putting the old list back failed") || e.contains("no longer starts with it by itself"), "{e}");
            }
            // Windows is never lost from it, and stays the first behind ours.
            let o = order(&b);
            assert!(o.contains(&0) && o.iter().find(|n| **n != 1) == Some(&0), "{o:?}");
        }
    }
}

#[test]
fn a_strange_list_is_left_alone() {
    let e = entry(&spot(7));
    let r = root("strange");
    let changes: [(&str, &dyn Fn(&MadeUp)); 9] = [
        ("strange", &|b| _ = b.vars.borrow_mut().remove("BootOrder")),
        ("strange", &|b| _ = b.vars.borrow_mut().insert("BootOrder".into(), vec![0, 0, 3])),
        ("strange", &|b| _ = b.vars.borrow_mut().insert("BootOrder".into(), vec![0, 0, 3, 0, 0, 0])),
        ("strange", &|b| _ = b.vars.borrow_mut().insert("BootOrder".into(), (0..129u16).flat_map(u16::to_le_bytes).collect())),
        ("could not be read", &|b| b.unreadable.set(true)),
        // Nothing else that the PC could start.
        ("has nothing else", &|b| b.vars.borrow_mut().iter_mut().filter(|v| v.0 != "BootOrder").for_each(|v| v.1[0] = 0)),
        ("has nothing else", &|b| b.vars.borrow_mut().retain(|k, _| k == "BootOrder")),
        ("Another program", &|b| _ = b.vars.borrow_mut().insert("BootNext".into(), vec![3, 0])),
        ("no room", &|b| (0..256).for_each(|n| _ = b.vars.borrow_mut().entry(format!("Boot{n:04X}")).or_insert(vec![1]))),
    ];
    for (i, (why, change)) in changes.iter().enumerate() {
        let b = board();
        change(&b);
        let e = try_once(&b, r, &e).unwrap_err();
        assert!(e.contains(why), "{i}: {e}");
        assert!(b.written.borrow().is_empty() && unnoted(r), "{i}");
    }
}

#[test]
fn nobody_elses_entry_is_taken_for_ours_or_written_over() {
    let r = root("others");
    let e = entry(&spot(7));
    // The lowest number that nothing has, also where an entry is in no order.
    let b = board();
    for n in [1, 2, 4] {
        b.vars.borrow_mut().insert(format!("Boot{n:04X}"), vec![1, 0, 0, 0, 0, 0, b'x', 0, 0, 0]);
    }
    // A number that is only named somewhere is not free either.
    b.vars.borrow_mut().insert("BootCurrent".into(), vec![5, 0]);
    try_once(&b, r, &e).unwrap();
    assert_eq!(order(&b), [0, 3, 0x2001, 6]);
    take_out(&b, r).unwrap();
    assert!(b.vars.borrow().contains_key("Boot0004") && !b.vars.borrow().contains_key("Boot0006"));

    // The same name with another file, or without a partition, is not ours.
    let other = MadeUp::with(&[(0, WINDOWS), (1, NAME)]);
    let before = vars(&other);
    assert_eq!(now(&other, r, &[e.clone()], true).unwrap(), Now::Out);
    take_out(&other, r).unwrap();
    assert_eq!(vars(&other), before);
}

#[test]
fn another_sticks_entry_gives_way() {
    let r = root("another-stick");
    let (old, new) = (entry(&spot(7)), entry(&spot(8)));
    let b = board();
    try_once(&b, r, &old).unwrap();
    b.restart(|_| true);
    every_time(&b, r, &old).unwrap();
    // The stick was made anew: the entry is for one that is no longer there.
    assert_eq!(now(&b, r, &[new.clone()], true).unwrap(), Now::Elsewhere);
    assert_eq!(b.restart(|e| !is_ours(e)), 0);
    try_once(&b, r, &new).unwrap();
    assert_eq!((order(&b), &b.vars.borrow()["Boot0001"]), (vec![0, 3, 0x2001, 1], &new));
    // Two of ours, from wherever: one stays.
    b.vars.borrow_mut().insert("Boot0009".into(), old);
    b.vars.borrow_mut().insert("BootOrder".into(), vec![0, 0, 1, 0, 9, 0, 3, 0]);
    b.vars.borrow_mut().remove("BootNext");
    try_once(&b, r, &new).unwrap();
    assert_eq!(order(&b), [0, 3, 1]);
    assert!(!b.vars.borrow().contains_key("Boot0009"));
}

#[test]
fn an_entry_the_bios_changed_is_still_ours() {
    let r = root("changed");
    let e = entry(&spot(7));
    let b = board();
    try_once(&b, r, &e).unwrap();
    b.restart(|_| true);
    // The way to the disk put before the partition, and something of the BIOS's own behind it all.
    let long = [&e[..6 + 34], &[1, 1, 6, 0, 0, 0x14, 2, 1, 12, 0, 0xd0, 0x41, 3, 0x0a, 0, 0, 0, 0], &e[6 + 34..], b"RC"].concat();
    b.vars.borrow_mut().insert("Boot0001".into(), long.clone());
    assert_eq!(now(&b, r, &[e.clone()], true).unwrap(), Now::Worked);
    // It works, so it stays as the BIOS has it.
    every_time(&b, r, &e).unwrap();
    assert_eq!(b.vars.borrow()["Boot0001"], long);
    // Turned off in the BIOS setup: not the first that starts, and on again when the person says so.
    b.vars.borrow_mut().get_mut("Boot0001").unwrap()[0] = 0;
    assert_eq!(now(&b, r, &[e.clone()], true).unwrap(), Now::Behind);
    every_time(&b, r, &e).unwrap();
    assert_eq!((order(&b), &b.vars.borrow()["Boot0001"]), (vec![1, 0, 3, 0x2001], &e));
    take_out(&b, r).unwrap();
    assert_eq!(order(&b), [0, 3, 0x2001]);
    // Gone altogether, as some do while the stick is out.
    let b = board();
    try_once(&b, r, &e).unwrap();
    b.restart(|_| true);
    b.vars.borrow_mut().remove("Boot0001");
    b.vars.borrow_mut().insert("BootOrder".into(), vec![0, 0, 3, 0]);
    assert_eq!(now(&b, r, &[e.clone()], true).unwrap(), Now::Out);
    assert!(every_time(&b, r, &e).unwrap_err().contains("gone"));
}

/// A PC, and what is around: everything is good for a try unless a test changes it.
struct Scene {
    pc: Pc,
    disks: Vec<Disk>,
    open: bool,
    fast: bool,
    files: (Option<Package>, bool),
    seen: bool,
    card: Option<bool>,
    rest: Rest,
    /// Another drive has other files on it.
    other: Option<(char, Option<Package>)>,
}

fn scene() -> Scene {
    let pc = Pc { uefi: Some(true), secure_boot: false, old_disk: false, encrypted: false, maker: String::new(), laptop: false };
    Scene { pc, disks: vec![inside(0), stick(1, Contents::Ours)], open: true, fast: false, files: (Some(Package::Plain), false), seen: true, card: None, rest: TIRED, other: None }
}

/// It sleeps in every way: on a desktop that is no matter for a start by itself.
const TIRED: Rest = Rest { alone: true, lid: true, button: true };

/// A laptop whose card stays awake, with sleep off.
fn laptop() -> Scene {
    let mut s = scene();
    (s.pc.laptop, s.card, s.rest) = (true, Some(true), Rest::default());
    s
}

/// A second stick with the program, F:.
fn two(s: &mut Scene) {
    let mut d = stick(2, Contents::Ours);
    d.parts[0].volume.as_mut().unwrap().letter = 'F';
    s.disks.push(d);
}

impl Scene {
    fn look(&self, b: &MadeUp, r: isize) -> Option<Boot> {
        let around = Around {
            open: self.open,
            fast: self.fast,
            spot: &|disk, offset| (self.seen && offset == MB).then(|| spot(6 + disk as u8)),
            files: &|l| self.other.filter(|o| o.0 == l).map_or(self.files, |o| (o.1, false)),
            card: self.card,
            rest: self.rest,
        };
        look(b, r, &self.disks, &targets(&self.disks, &RULES), &self.pc, &around)
    }
}

#[test]
fn it_is_only_offered_where_it_can_work() {
    let (b, r) = (board(), root("offered"));
    let good = scene().look(&b, r).unwrap();
    assert_eq!((good.now, good.hurdle, good.act()), (Now::Out, None, Act::Try));
    assert_eq!(good.place.unwrap().entry, entry(&spot(7)));
    // Nothing to say: no stick of ours, or a laptop with a card that this setup cannot keep awake.
    for change in [(|s| s.disks[1] = stick(1, files())) as fn(&mut Scene), |s| s.pc.laptop = true] {
        let mut s = scene();
        change(&mut s);
        assert_eq!(s.look(&b, r), None);
        b.unreadable.set(true);
        assert_eq!(s.look(&b, r), None);
        b.unreadable.set(false);
    }
    let hurdles: [(fn(&mut Scene), Hurdle, Act); 9] = [
        (|s| s.files.0 = None, Hurdle::Files('E'), Act::Not),
        (|s| s.pc.secure_boot = true, Hurdle::Secure('E'), Act::Not),
        (|s| s.files.1 = true, Hurdle::Window, Act::Not),
        (|s| s.open = false, Hurdle::Window, Act::Not),
        (|s| s.seen = false, Hurdle::Partition('E'), Act::Not),
        (|s| s.fast = true, Hurdle::Fast, Act::HowFast),
        // The first thing to do comes first.
        (|s| (s.fast, s.open) = (true, false), Hurdle::Window, Act::Not),
        (|s| (s.open, s.files.0) = (false, None), Hurdle::Files('E'), Act::Not),
        (|s| (s.seen, s.files.0) = (false, None), Hurdle::Files('E'), Act::Not),
    ];
    for (i, (change, hurdle, act)) in hurdles.into_iter().enumerate() {
        let mut s = scene();
        change(&mut s);
        let got = s.look(&b, r).unwrap();
        assert_eq!((got.now, got.hurdle, got.act()), (Now::Out, Some(hurdle), act), "{i}");
        work(&b, r, &got, got.act(), &|_| Ok(())).unwrap();
    }
    // Two of them: the one that is picked in the list counts, and what is in the way of both comes first.
    let mut s = scene();
    two(&mut s);
    let got = s.look(&b, r).unwrap();
    assert_eq!((got.hurdle, got.act(), &got.place), (Some(Hurdle::Several), Act::Not, &None));
    assert!(crate::steps::boot(&got).0.contains("(E:, F:)"));
    for picked in [None, Some('G')] {
        assert_eq!(got.clone().with(picked), got);
    }
    for (letter, n) in [('E', 7), ('F', 8)] {
        let one = got.clone().with(Some(letter));
        assert_eq!((one.hurdle, one.act()), (None, Act::Try));
        assert_eq!(one.place.as_ref().map(|p| (p.letter, p.entry.clone())), Some((letter, entry(&spot(n)))));
        assert!(crate::steps::boot(&one).0.contains(&format!("from {letter}:")));
        assert!(question(&one).contains(&format!("{letter}: ")));
    }
    (s.fast, s.open) = (true, false);
    assert_eq!(s.look(&b, r).unwrap().hurdle, Some(Hurdle::Window));
    s.open = true;
    assert_eq!(s.look(&b, r).unwrap().act(), Act::HowFast);
    // Only one of the two has this setup's files.
    (s.fast, s.other) = (false, Some(('F', None)));
    let got = s.look(&b, r).unwrap();
    assert_eq!((got.hurdle, got.act()), (Some(Hurdle::Several), Act::Not));
    assert_eq!(got.clone().with(Some('E')).act(), Act::Try);
    assert_eq!((got.clone().with(Some('F')).hurdle, got.with(Some('F')).act()), (Some(Hurdle::Files('F')), Act::Not));
    // The same the other way round: what is wrong with the first is not wrong with both.
    s.other = Some(('E', None));
    let got = s.look(&b, r).unwrap();
    assert_eq!((got.hurdle, got.with(Some('F')).act()), (Some(Hurdle::Several), Act::Try));
    b.unreadable.set(true);
    assert_eq!(scene().look(&b, r).unwrap().act(), Act::Not);
    b.unreadable.set(false);
    assert!(b.written.borrow().is_empty(), "nothing was written by any of that");
    // For Secure Boot, on or off.
    for on in [true, false] {
        let mut s = scene();
        (s.pc.secure_boot, s.files.0) = (on, Some(Package::Secure));
        assert_eq!(s.look(&b, r).unwrap().act(), Act::Try);
    }
}

/// From the first click to the last, with the program on two sticks: all of it goes to the one that was picked.
#[test]
fn with_two_of_them_the_picked_one_starts() {
    let (b, r) = (board(), root("two"));
    let mut s = scene();
    two(&mut s);
    let before = b.vars.borrow().clone();
    let first = s.look(&b, r).unwrap();
    work(&b, r, &first, Act::Try, &|_| panic!("nothing is picked")).unwrap();
    assert!(b.written.borrow().is_empty());
    let noted = std::cell::Cell::new(None);
    work(&b, r, &first.with(Some('F')), Act::Try, &|l| Ok(noted.set(Some(l)))).unwrap();
    assert_eq!(noted.get(), Some('F'));
    // From here on the entry says which one it is, whatever is picked.
    for (act, now) in [(Act::TakeOut, Now::Waits), (Act::EveryTime, Now::Worked)] {
        let got = s.look(&b, r).unwrap();
        assert_eq!((got.now, got.act(), got.several.len()), (now, act, 0));
        assert_eq!(got.place.as_ref().unwrap().letter, 'F');
        assert_eq!(got.clone().with(Some('E')), got);
        if now == Now::Waits {
            b.restart(|_| true);
        } else {
            work(&b, r, &got, act, &|_| Ok(())).unwrap();
        }
    }
    b.restart(|_| true);
    let got = s.look(&b, r).unwrap();
    assert_eq!((got.now, got.place.as_ref().unwrap().letter), (Now::First { through: true }, 'F'));
    assert_eq!(b.vars.borrow().values().filter(|v| **v == entry(&spot(8)) || **v == entry(&spot(7))).count(), 1);
    // Out again: the choice is back, and so is the old list.
    work(&b, r, &got, Act::TakeOut, &|_| Ok(())).unwrap();
    assert_eq!(s.look(&b, r).unwrap().several.len(), 2);
    assert_eq!(b.vars.borrow().get("BootOrder"), before.get("BootOrder"));
}

#[test]
fn a_laptop_gets_it_once_its_card_stays_awake_and_sleep_is_off() {
    let (b, r) = (board(), root("laptop"));
    let lid = Rest { lid: true, ..Rest::default() };
    let ways: [(fn(&mut Scene), Option<Hurdle>, Act); 9] = [
        (|_| {}, None, Act::Try),
        (|s| s.card = Some(false), Some(Hurdle::Card), Act::Not),
        (|s| s.rest.lid = true, Some(Hurdle::Sleep(lid)), Act::HowSleep(lid)),
        (|s| s.rest = TIRED, Some(Hurdle::Sleep(TIRED)), Act::HowSleep(TIRED)),
        // The first thing to do comes first: the card before the big window, and sleep last.
        (|s| (s.card, s.open, s.rest) = (Some(false), false, TIRED), Some(Hurdle::Card), Act::Not),
        (|s| (s.card, s.files.1) = (Some(false), true), Some(Hurdle::Card), Act::Not),
        (|s| (s.open, s.rest) = (false, TIRED), Some(Hurdle::Window), Act::Not),
        (|s| (s.fast, s.rest) = (true, TIRED), Some(Hurdle::Fast), Act::HowFast),
        (|s| (s.card, s.files.0) = (Some(false), None), Some(Hurdle::Files('E')), Act::Not),
    ];
    for (i, (change, hurdle, act)) in ways.into_iter().enumerate() {
        let mut s = laptop();
        change(&mut s);
        let got = s.look(&b, r).unwrap();
        assert_eq!((got.now, got.hurdle, got.act(), got.laptop), (Now::Out, hurdle, act, true), "{i}");
        if act != Act::Try {
            work(&b, r, &got, act, &|_| Ok(())).unwrap();
        }
    }
    assert!(b.written.borrow().is_empty(), "nothing was written by any of that");

    // Every question before a start by itself says what is different on a laptop.
    let told = |s: &Scene, act: Act| {
        let boot = s.look(&b, r).unwrap();
        assert_eq!(boot.act(), act);
        let there = question(&boot).contains("Do not let it sleep");
        assert!(!question(&Boot { laptop: false, ..boot.clone() }).contains("laptop"));
        work(&b, r, &boot, act, &|_| Ok(())).unwrap();
        there
    };
    assert!(told(&laptop(), Act::Try));
    b.restart(|_| true);
    // Between the try and "Every time" it may sleep again, or the card may.
    let with = |card, rest| Scene { card: Some(card), rest, ..laptop() }.look(&b, r).unwrap();
    assert_eq!((with(true, lid).now, with(true, lid).act()), (Now::Worked, Act::HowSleep(lid)));
    assert_eq!((with(false, lid).hurdle, with(false, lid).act()), (Some(Hurdle::Card), Act::TakeOut));
    assert!(told(&laptop(), Act::EveryTime));
    // It is first, and a new driver lets the card sleep again, or somebody turned sleep on: said, and it can go.
    for (card, rest, says) in [(true, Rest::default(), "Hold N"), (false, Rest::default(), "see the line above"), (false, TIRED, "see the line above"), (true, lid, "goes to sleep again")] {
        let got = with(card, rest);
        assert_eq!((got.now, got.act()), (Now::First { through: true }, Act::TakeOut));
        assert!(crate::steps::boot(&got).0.contains(says), "{}", crate::steps::boot(&got).0);
    }
    // Also where the sound driver is gone altogether.
    assert_eq!(Scene { card: None, ..laptop() }.look(&b, r).unwrap().act(), Act::TakeOut);
    assert!(!told(&laptop(), Act::TakeOut));
}

#[test]
fn a_laptop_that_still_sleeps_is_seen() {
    use crate::rest::{Has, Setting, how};
    let all = Has { power: true, sleep: true, lid: true, sleeps: true, hibernates: true };
    // On battery, on mains.
    let of = |has, set: &[(Setting, [u32; 2])]| Rest::of(has, |s, battery| set.iter().find(|x| x.0 == s).map(|x| x.1[usize::from(!battery)]));
    let off = [(Setting::After, [0, 0]), (Setting::Hibernate, [0, 0]), (Setting::Lid, [0, 3]), (Setting::Power, [3, 0]), (Setting::Sleep, [4, 0])];
    // Windows says nothing, or everything is off; what the lid and the buttons do besides is no sleep.
    assert!(!of(all, &[]).any() && !of(all, &off).any());
    let alone = Rest { alone: true, ..Rest::default() };
    let lid = Rest { lid: true, ..Rest::default() };
    let button = Rest { button: true, ..Rest::default() };
    for (setting, values, want) in [
        (Setting::After, [900, 0], alone),
        (Setting::After, [0, 1800], alone),
        (Setting::Hibernate, [0, 10800], alone),
        (Setting::Lid, [1, 0], lid),
        (Setting::Lid, [3, 2], lid),
        (Setting::Power, [0, 1], button),
        (Setting::Sleep, [2, 0], button),
    ] {
        let mut set = off.to_vec();
        set.iter_mut().find(|x| x.0 == setting).unwrap().1 = values;
        assert_eq!(of(all, &set), want, "{setting:?} {values:?}");
        // One that it does not have does not count.
        let none = Has { power: false, sleep: false, lid: false, sleeps: false, hibernates: false };
        assert!(!of(none, &set).any(), "{setting:?}");
    }
    // It can hibernate and not sleep: only that counts.
    let has = Has { sleeps: false, ..all };
    assert!(!of(has, &[(Setting::Lid, [1, 1]), (Setting::After, [60, 60])]).any() && of(has, &[(Setting::Lid, [2, 2])]).lid);
    // Only what is still on is in the list.
    assert!(how(lid).contains("- when you close the lid\n") && !how(lid).contains("- by itself") && !how(lid).contains("- with its power"));
    assert_eq!(how(TIRED).matches("\n- ").count(), 3);
    // Windows can be asked for it here.
    crate::rest::read();
}

#[test]
fn the_button_does_what_it_says_all_the_way() {
    let (b, r) = (board(), root("button"));
    let before = vars(&b);
    let mut s = scene();
    let click = |s: &Scene, act: Act| {
        let boot = s.look(&b, r).unwrap();
        assert_eq!(boot.act(), act, "{boot:?}");
        assert!(!question(&boot).is_empty() && !done(act).is_empty());
        let before_this = vars(&b);
        let told = std::cell::Cell::new(None);
        let well = |letter| {
            // Before the list is touched.
            assert_eq!(vars(&b), before_this);
            told.set(Some(letter));
            Ok(())
        };
        work(&b, r, &boot, act, &well).unwrap();
        // The big window is open: the start program hears that this start went well.
        assert_eq!(told.get(), matches!(act, Act::Try | Act::EveryTime).then_some('E'));
        s.look(&b, r)
    };
    assert_eq!(click(&s, Act::Try).unwrap().now, Now::Waits);
    // Taken back before the restart.
    assert_eq!(click(&s, Act::TakeOut).unwrap().now, Now::Out);
    assert_eq!(vars(&b), before);
    click(&s, Act::Try);
    b.restart(|_| true);
    // Newer files on it: back to the button. Not after another stick was made, or with no entry yet.
    let worked = s.look(&b, r).unwrap();
    assert!(worked.now == Now::Worked && worked.goes_on('E') && !worked.goes_on('F'));
    assert!(!scene().look(&board(), root("no entry")).unwrap().goes_on('E'));
    // Fast Startup came on again: first that. Then every time.
    s.fast = true;
    assert_eq!(s.look(&b, r).unwrap().act(), Act::HowFast);
    s.fast = false;
    assert_eq!(click(&s, Act::EveryTime).unwrap().now, Now::First { through: true });
    // Also with Fast Startup on, without the stick, on what has become a laptop, or with older files, it can go.
    let ways: [fn(&mut Scene); 5] = [|_| {}, |s| s.fast = true, |s| s.disks.truncate(1), |s| s.pc.laptop = true, |s| s.files = (None, true)];
    for change in ways {
        let mut s = scene();
        change(&mut s);
        assert_eq!(s.look(&b, r).unwrap().act(), Act::TakeOut);
    }
    // Two sticks: the one with the entry counts.
    let mut two = stick(2, Contents::Ours);
    two.parts[0].volume.as_mut().unwrap().letter = 'F';
    s.disks.push(two);
    assert_eq!(s.look(&b, r).unwrap().place.unwrap().letter, 'E');
    s.disks.pop();
    // Something else goes first: nothing is open then, and that is no hurdle.
    b.vars.borrow_mut().insert("BootOrder".into(), vec![0, 0, 1, 0, 3, 0, 1, 0x20]);
    b.restart(|_| true);
    s.open = false;
    assert_eq!(click(&s, Act::FirstAgain).unwrap().now, Now::First { through: false });
    assert_eq!(click(&s, Act::TakeOut), scene().look(&b, r).map(|b| Boot { hurdle: Some(Hurdle::Window), open: false, ..b }));
    b.vars.borrow_mut().remove("BootCurrent");
    assert_eq!(vars(&b), before);
}

/// A board that puts Windows first at every start: to put it first again does not last there, so it can go out
/// of the list from there too, and the question says what to do instead.
#[test]
fn where_the_bios_puts_windows_first_it_can_go_out() {
    let (b, r) = (board(), root("sorts"));
    let before = vars(&b);
    let mut s = scene();
    let does = |s: &Scene, act: Act| work(&b, r, &s.look(&b, r).unwrap(), act, &|_| Ok(())).unwrap();
    does(&s, Act::Try);
    assert_eq!(b.restart(|_| true), 1);
    does(&s, Act::EveryTime);
    s.open = false;
    for _ in 0..2 {
        assert_eq!(order(&b)[0], 1);
        // As the board of issue 38 does: ours is behind Windows' again.
        b.vars.borrow_mut().insert("BootOrder".into(), vec![0, 0, 3, 0, 1, 0, 1, 0x20]);
        assert_eq!(b.restart(|_| true), 0);
        let boot = s.look(&b, r).unwrap();
        assert_eq!((boot.now, boot.act()), (Now::Behind, Act::FirstAgain));
        assert!(question(&boot).contains("some BIOSes put Windows first at every start"));
        does(&s, Act::FirstAgain);
    }
    b.vars.borrow_mut().insert("BootOrder".into(), vec![0, 0, 3, 0, 1, 0, 1, 0x20]);
    assert_eq!(b.restart(|_| true), 0);
    does(&s, Act::TakeOut);
    assert!(unnoted(r) && s.look(&b, r).unwrap().now == Now::Out);
    b.vars.borrow_mut().remove("BootCurrent");
    assert_eq!(vars(&b), before);
}

/// The PC was restarted after the try, before the next click: no boot menu is needed to go on.
#[test]
fn another_try_needs_no_boot_menu() {
    let (b, r) = (board(), root("another"));
    let before = vars(&b);
    let mut s = scene();
    let told = std::cell::Cell::new(0);
    let does = |s: &Scene, act: Act| work(&b, r, &s.look(&b, r).unwrap(), act, &|_| { told.set(told.get() + 1); Ok(()) }).unwrap();
    does(&s, Act::Try);
    assert_eq!(told.take(), 1);
    assert_eq!((b.restart(|_| true), b.restart(|_| true)), (1, 0));
    s.open = false;
    let missed = s.look(&b, r).unwrap();
    assert_eq!((missed.now, missed.hurdle, missed.act()), (Now::Missed, None, Act::Again));
    // What the button does not stand for is not done.
    let tried = vars(&b);
    for act in [Act::Not, Act::Try, Act::EveryTime, Act::FirstAgain, Act::HowFast] {
        does(&s, act);
        assert_eq!(vars(&b), tried, "{act:?}");
    }
    // Once more: only the next start, and nothing says that this Windows has the big window.
    does(&s, Act::Again);
    assert_eq!((order(&b), told.get()), (vec![0, 3, 0x2001, 1], 0));
    assert_eq!(s.look(&b, r).unwrap().now, Now::Waits);
    assert_eq!(b.restart(|_| true), 1);
    s.open = true;
    does(&s, Act::EveryTime);
    assert_eq!((order(&b)[0], told.take()), (1, 1));
    does(&s, Act::TakeOut);

    // With the big window from the boot menu in between, the start program hears of it.
    does(&s, Act::Try);
    assert_eq!((b.restart(|_| true), b.restart(|_| true)), (2, 0));
    told.set(0);
    does(&s, Act::Again);
    assert_eq!(told.take(), 1);
    assert_eq!((b.restart(|_| true), b.restart(|_| true)), (2, 0));
    // Something is in the way: first that, or out.
    let ways: [(fn(&mut Scene), Act); 5] = [
        (|s| s.fast = true, Act::HowFast),
        (|s| s.files.1 = true, Act::TakeOut),
        (|s| s.files.0 = None, Act::TakeOut),
        (|s| s.pc.secure_boot = true, Act::TakeOut),
        (|s| s.disks.truncate(1), Act::TakeOut),
    ];
    for (i, (change, act)) in ways.into_iter().enumerate() {
        let mut s = scene();
        s.open = false;
        change(&mut s);
        assert_eq!(s.look(&b, r).unwrap().act(), act, "{i}");
    }
    // The other answer to the question.
    does(&s, Act::TakeOut);
    b.vars.borrow_mut().remove("BootCurrent");
    assert_eq!(vars(&b), before);
}

#[test]
fn the_report_says_once_that_windows_came_up() {
    let dir = super::folder("well");
    let root = format!("{}\\", dir.display());
    let path = dir.join("scorpions-rebar.txt");
    // No report: nothing to say, and no file made.
    well(&root).unwrap();
    assert!(!path.exists());
    std::fs::write(&path, "Scorpion's Rebar 1\r\nbig window, by the PC's clock: 2026-12-31 15:05\r\n").unwrap();
    well(&root).unwrap();
    well(&root).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert_eq!(text, "Scorpion's Rebar 1\r\nbig window, by the PC's clock: 2026-12-31 15:05\r\n\r\nWindows came up with the big window.\r\n");
    // It cannot be written: said, and the boot list stays as it is.
    std::fs::write(&path, "x").unwrap();
    let mut p = std::fs::metadata(&path).unwrap().permissions();
    p.set_readonly(true);
    std::fs::set_permissions(&path, p.clone()).unwrap();
    let why = well(&root).unwrap_err();
    assert!(why.contains("scorpions-rebar.txt"), "{why}");
    let (b, r) = (board(), super::boot::root("well"));
    let before = vars(&b);
    let got = scene().look(&b, r).unwrap();
    assert_eq!(work(&b, r, &got, got.act(), &|_| Err(why.clone())), Err(why.clone()));
    assert_eq!(vars(&b), before);
    #[allow(clippy::permissions_set_readonly_false)]
    p.set_readonly(false);
    std::fs::set_permissions(&path, p).unwrap();
    std::fs::remove_dir_all(dir).unwrap();
}

/// The start program looks for the same words.
#[test]
fn both_programs_know_the_same_words() {
    let there = |file: &str, line: String| {
        let text = std::fs::read_to_string(format!("{}/../src/{file}", env!("CARGO_MANIFEST_DIR"))).unwrap();
        assert!(text.contains(&line), "{file}: {line}");
    };
    there("clock.rs", format!("pub const WELL: &str = {WELL:?};"));
    there("files.rs", format!("pub const REPORT: &str = {:?};", format!("\\{REPORT}")));
}

#[test]
fn a_partitions_place_in_the_table_is_read_as_a_board_does() {
    let mbr = |entries: &[(usize, u8, u32, u32)]| {
        let mut b = vec![0u8; 8192];
        b[440..444].copy_from_slice(&[1, 2, 3, 4]);
        b[510..512].copy_from_slice(&[0x55, 0xaa]);
        for (i, kind, start, count) in entries {
            let e = 446 + 16 * i;
            b[e + 4] = *kind;
            b[e + 8..e + 12].copy_from_slice(&start.to_le_bytes());
            b[e + 12..e + 16].copy_from_slice(&count.to_le_bytes());
        }
        b
    };
    let find = |b: &[u8], sector: u64, offset: u64| spot_in(sector, offset, |at, len| b.get(at as usize..at as usize + len).map(Into::into));
    let stick = mbr(&[(0, 0x0c, 2048, 100_000), (1, 7, 200_000, 50_000)]);
    let mut signature = [0; 16];
    signature[..4].copy_from_slice(&[1, 2, 3, 4]);
    assert_eq!(find(&stick, 512, MB), Some(Spot { gpt: false, number: 1, start: 2048, sectors: 100_000, signature }));
    assert_eq!(find(&stick, 512, 200_000 * 512).unwrap().number, 2);
    assert_eq!(find(&mbr(&[(0, 0x0c, 256, 100_000)]), 4096, MB).unwrap().start, 256);
    // None there, in an extended one, no table, no signature, an odd sector, a gap before it.
    assert_eq!(find(&stick, 512, 2 * MB), None);
    assert_eq!(find(&stick, 512, 0), None);
    assert_eq!(find(&stick, 520, MB), None);
    assert_eq!(find(&mbr(&[(0, 0x0f, 2048, 100_000)]), 512, MB), None);
    assert_eq!(find(&vec![0; 8192], 512, MB), None);
    let mut blank = stick.clone();
    blank[440..444].fill(0);
    assert_eq!(find(&blank, 512, MB), None);
    assert_eq!(find(&mbr(&[(1, 0x0c, 2048, 100_000)]), 512, MB), None);

    for sector in [512usize, 4096] {
        let mut disk = mbr(&[(0, 0xee, 1, u32::MAX)]);
        disk.resize(16 * 4096, 0);
        disk[sector..sector + 8].copy_from_slice(b"EFI PART");
        disk[sector + 72..sector + 80].copy_from_slice(&2u64.to_le_bytes());
        disk[sector + 80..sector + 84].copy_from_slice(&128u32.to_le_bytes());
        disk[sector + 84..sector + 88].copy_from_slice(&128u32.to_le_bytes());
        // The third and the fifth place are in use: a board counts the places.
        for (i, name, start) in [(2usize, 8u8, 34u64), (4, 9, 2048)] {
            let e = 2 * sector + 128 * i;
            disk[e..e + 16].fill(0xaa);
            disk[e + 16..e + 32].fill(name);
            disk[e + 32..e + 40].copy_from_slice(&start.to_le_bytes());
            disk[e + 40..e + 48].copy_from_slice(&(start + 999).to_le_bytes());
        }
        let at = 2048 * sector as u64;
        assert_eq!(find(&disk, sector as u64, at), Some(Spot { gpt: true, number: 5, start: 2048, sectors: 1000, signature: [9; 16] }));
        assert_eq!(find(&disk, sector as u64, at + sector as u64), None);
        for (from, to) in [(sector, sector + 8), (sector + 80, sector + 84), (sector + 84, sector + 88), (sector + 72, sector + 80)] {
            let mut bad = disk.clone();
            bad[from..to].fill(0xff);
            assert_eq!(find(&bad, sector as u64, at), None);
        }
    }
}

#[test]
fn the_big_window_and_fast_startup_are_seen() {
    let c = |maker: &str, mb: u64| (format!("PCI\\VEN_{maker}&DEV_1234&SUBSYS_0&REV_A1\\4&1"), mb * MB);
    for (cards, want) in [
        (vec![c("10DE", 8192)], true),
        (vec![c("10de", 512)], true),
        (vec![c("10DE", 256)], false),
        (vec![], false),
        // The graphics in the processor do not count beside one of NVIDIA's.
        (vec![c("10DE", 256), c("1002", 2048)], false),
        (vec![c("10DE", 8192), c("8086", 256)], true),
        (vec![c("1002", 8192), c("8086", 256)], true),
        (vec![c("8086", 16384)], true),
        (vec![c("8086", 256)], false),
        (vec![c("1234", 16384)], false),
    ] {
        assert_eq!(open(&cards), want, "{cards:?}");
    }
    for (own, rule, hibernation, want) in [
        (Some(1), None, None, true),
        (Some(1), None, Some(1), true),
        (Some(1), None, Some(0), false),
        (Some(0), None, Some(1), false),
        (None, None, Some(1), false),
        (Some(1), Some(0), Some(1), false),
        (Some(0), Some(1), Some(1), true),
    ] {
        let answer = |key: &str, value: &str| match value {
            "HibernateEnabled" => hibernation,
            _ if key.starts_with("SOFTWARE") => rule,
            _ => own,
        };
        assert_eq!(fast(answer), want, "{own:?} {rule:?} {hibernation:?}");
    }
}

/// The files on the stick have to be the ones this setup brings.
#[test]
fn only_this_setups_own_files_count() {
    let dir = folder("boot-files");
    let root = format!("{}\\", dir.display());
    assert_eq!(on_it(&root), (None, false));
    for p in [Package::Plain, Package::Secure] {
        for f in p.files() {
            let path = dir.join(f.path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, f.data).unwrap();
        }
        assert_eq!(on_it(&root), (Some(p), false));
        for f in p.files().iter().filter(|f| f.path.ends_with(".EFI") || f.path.ends_with(".efi")) {
            let mut other = f.data.to_vec();
            *other.last_mut().unwrap() ^= 1;
            std::fs::write(dir.join(f.path), other).unwrap();
            assert_eq!(on_it(&root).0, None, "{}", f.path);
            std::fs::write(dir.join(f.path), f.data).unwrap();
        }
    }
    std::fs::write(dir.join("scorpions-rebar-failed.txt"), "x").unwrap();
    assert!(on_it(&root).1);
}

/// Every line and its button, in every way it can be.
pub fn every_boot() -> Vec<Boot> {
    let nows = [Now::Out, Now::Waits, Now::Worked, Now::Missed, Now::First { through: true }, Now::First { through: false }, Now::Behind, Now::Elsewhere];
    let hurdles = [None, Some(Hurdle::List), Some(Hurdle::Several), Some(Hurdle::Files('E')), Some(Hurdle::Secure('E')), Some(Hurdle::Partition('E')), Some(Hurdle::Window), Some(Hurdle::Fast), Some(Hurdle::Card), Some(Hurdle::Sleep(TIRED))];
    let place = |letter| Place { letter, title: String::new(), entry: Vec::new() };
    let several = |letters: &str| letters.chars().map(|l| One { letter: l, place: Some(place(l)), hurdle: None }).collect::<Vec<_>>();
    // One of two is picked.
    let picked = Boot { now: Now::Out, hurdle: None, place: Some(place('E')), fast: false, encrypted: false, open: true, laptop: false, several: several("EF") };
    let mut all = vec![picked];
    for now in nows {
        for hurdle in hurdles {
            for fast in [false, true] {
                all.push(Boot { now, hurdle, place: None, fast, encrypted: fast, open: false, laptop: fast, several: several(if hurdle == Some(Hurdle::Several) { "EFGH" } else { "" }) });
            }
        }
    }
    all
}

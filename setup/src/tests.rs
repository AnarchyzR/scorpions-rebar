//! The rules that keep people's files safe, each one on made-up drives.

use crate::disks::{gpt_behind, layout};
use crate::lang::{self, LANGS, Lang, parse};
use crate::package::Package;
use crate::pc::Pc;
use crate::steps;
use crate::targets::*;
use crate::update::{self, Program, Version};
use crate::win::{HANDLE, Key, Value, failing_write, font, private_registry, room, system_folder, wide};
use crate::{amd, amd::State, awake};
use std::collections::{BTreeSet, HashMap};

mod boot;

fn volume(letter: char, fs: &str, contents: Contents) -> Volume {
    Volume { letter, label: String::new(), fs: fs.into(), free: 100 * GB, in_use: false, encrypted: Some(false), asleep: false, contents }
}

fn part(offset: u64, size: u64, volume: Option<Volume>) -> Part {
    Part { offset, size, kind: Kind::Data, active: false, logical: false, volume }
}

fn files() -> Contents {
    Contents::Files(vec!["Photos".into()], 3)
}

/// A drive in the PC, full to the end with Windows on C:.
fn inside(number: u32) -> Disk {
    let mut c = volume('C', "NTFS", files());
    c.in_use = true;
    Disk {
        number,
        name: "Drive".into(),
        serial: "1".into(),
        bus: Bus::Internal,
        removable: false,
        size: 500 * GB,
        style: Style::Gpt([1; 16]),
        usable: (MB, 500 * GB - MB),
        parts: vec![part(MB, 500 * GB - 2 * MB, Some(c))],
        dynamic: false,
    }
}

fn stick(number: u32, contents: Contents) -> Disk {
    Disk {
        number,
        name: "Stick".into(),
        serial: "2".into(),
        bus: Bus::Usb,
        removable: true,
        size: 29 * GB,
        style: Style::Mbr(7),
        usable: (MB, 29 * GB - MB),
        parts: vec![part(MB, 28 * GB, Some(volume('E', "FAT32", contents)))],
        dynamic: false,
    }
}

fn actions(disks: &[Disk]) -> Vec<Action> {
    targets(disks, &RULES).into_iter().map(|t| t.action).collect()
}

/// A second partition behind a Windows drive that is too full to give room: only it can be offered.
fn second(mut v: Volume, size: u64) -> Disk {
    v.free = v.free.min(GB);
    let mut d = inside(0);
    d.parts[0].size = 300 * GB;
    d.parts[0].volume.as_mut().unwrap().free = GB;
    d.parts.push(part(d.parts[0].offset + 300 * GB, size, Some(v)));
    d.usable.1 = d.parts[1].offset + size;
    d
}

#[test]
fn only_real_sticks_are_erased() {
    assert_eq!(actions(&[stick(3, files())]), [Action::Stick { size: 0 }]);
    let changes: [fn(&mut Disk); 8] = [
        // A USB hard drive, or a stick that says it is one.
        |d| d.removable = false,
        |d| d.bus = Bus::Other,
        |d| d.bus = Bus::Virtual,
        // A drive in the PC in a bay that can be opened.
        |d| d.bus = Bus::Internal,
        |d| d.dynamic = true,
        // Windows runs from it, or this setup was started from it.
        |d| d.parts[0].volume.as_mut().unwrap().in_use = true,
        |d| d.size = SMALLEST - 1,
        |d| {
            d.bus = Bus::Internal;
            d.removable = false;
            d.parts[0].volume.as_mut().unwrap().free = 0;
            d.parts[0].size = d.usable.1 - MB;
        },
    ];
    for (i, change) in changes.iter().enumerate() {
        let mut d = stick(3, files());
        change(&mut d);
        assert_eq!(actions(&[d]), [], "change {i}");
    }
}

#[test]
fn the_question_says_what_a_stick_holds() {
    let t = &targets(&[stick(3, files())], &RULES)[0];
    assert!(t.title.contains("E:") && t.title.contains("Stick") && t.title.contains("29 GB"));
    let (text, risky) = steps::question(t);
    assert!(risky && text.starts_with("ERASE") && text.contains("Photos and 3 more") && text.contains("Stick"));

    let mut blank = stick(3, Contents::Empty);
    blank.parts.clear();
    assert!(targets(&[blank], &RULES)[0].detail.contains("cannot read"), "nothing seen is not empty");
    let mut unknown = stick(3, Contents::Empty);
    unknown.parts[0].volume = None;
    assert!(targets(&[unknown], &RULES)[0].detail.contains("cannot read"), "never called empty");
    assert!(targets(&[stick(3, Contents::Unreadable)], &RULES)[0].detail.contains("cannot read"));
    assert!(targets(&[stick(3, Contents::Empty)], &RULES)[0].detail.contains("empty now"));
}

#[test]
fn big_sticks_get_a_partition_windows_can_format() {
    let mut d = stick(3, files());
    d.size = 256 * GB;
    let [Action::Stick { size }] = actions(&[d])[..] else { panic!() };
    assert!(size > 0 && size < FAT32_MAX);
}

#[test]
fn a_partition_with_anything_on_it_is_never_offered() {
    let offered = |v: Volume| actions(&[second(v, 10 * GB)]);
    assert_eq!(offered(volume('D', "FAT32", Contents::Empty)), [Action::Fill { letter: 'D' }]);
    assert_eq!(offered(volume('D', "NTFS", Contents::Empty)), [Action::Format { letter: 'D' }]);
    for fs in ["FAT32", "NTFS", "exFAT", ""] {
        for contents in [files(), Contents::Unreadable] {
            assert_eq!(offered(volume('D', fs, contents)), [], "{fs}");
        }
    }
    // Unformatted to Windows: may be Linux, VeraCrypt or a locked drive.
    assert_eq!(offered(volume('D', "", Contents::Empty)), []);
    let mut v = volume('D', "NTFS", Contents::Empty);
    v.encrypted = Some(true);
    assert_eq!(offered(v.clone()), []);
    v.encrypted = Some(false);
    v.in_use = true;
    assert_eq!(offered(v), []);
}

#[test]
fn partitions_that_are_not_for_files_are_never_offered() {
    let changes: [fn(&mut Part); 4] =
        [|p| p.kind = Kind::Special, |p| p.kind = Kind::Extended, |p| p.active = true, |p| p.volume = None];
    for (i, change) in changes.iter().enumerate() {
        let mut d = second(volume('D', "FAT32", Contents::Empty), 10 * GB);
        change(&mut d.parts[1]);
        assert_eq!(actions(&[d]), [], "change {i}");
    }
    // Too small; and too big for Windows to format, but fine if it is FAT32 already.
    assert_eq!(actions(&[second(volume('D', "FAT32", Contents::Empty), SMALLEST - 1)]), []);
    assert_eq!(actions(&[second(volume('D', "NTFS", Contents::Empty), FAT32_MAX + 1)]), []);
    assert_eq!(actions(&[second(volume('D', "FAT32", Contents::Empty), FAT32_MAX + 1)]), [Action::Fill { letter: 'D' }]);
}

#[test]
fn an_old_copy_is_updated_without_erasing() {
    assert_eq!(actions(&[second(volume('D', "FAT32", Contents::Ours), GB)]), [Action::Update { letter: 'D' }]);
    assert_eq!(actions(&[second(volume('D', "NTFS", Contents::Ours), GB)]), []);
    assert_eq!(actions(&[stick(3, Contents::Ours)]), [Action::Update { letter: 'E' }, Action::Stick { size: 0 }]);
}

#[test]
fn room_for_a_new_partition() {
    let c = Action::Create { shrink: Some('C') };
    assert_eq!(actions(&[inside(0)]), [c.clone()]);
    let changes: [fn(&mut Disk); 9] = [
        // Another Windows sleeps there; a disk without partitions may be in use whole.
        |d| d.parts[0].volume.as_mut().unwrap().asleep = true,
        |d| d.parts.clear(),
        |d| d.parts[0].volume.as_mut().unwrap().free = NEW + KEEP_FREE - 1,
        |d| d.parts[0].volume.as_mut().unwrap().encrypted = Some(true),
        |d| d.parts[0].volume.as_mut().unwrap().encrypted = None,
        |d| d.parts[0].volume.as_mut().unwrap().fs = "ReFS".into(),
        |d| d.parts[0].logical = true,
        |d| d.style = Style::None,
        |d| d.dynamic = true,
    ];
    for (i, change) in changes.iter().enumerate() {
        let mut d = inside(0);
        change(&mut d);
        // A logical partition does not count as used space of its own; its box does.
        if d.parts.first().is_some_and(|p| p.logical) {
            d.parts.push(Part { kind: Kind::Extended, logical: false, volume: None, ..d.parts[0].clone() });
        }
        assert_eq!(actions(&[d]), [], "change {i}");
    }
    // Unused space is taken first, and no drive gets smaller.
    let mut d = inside(0);
    d.parts[0].size -= GB;
    assert_eq!(actions(&[d]), [Action::Create { shrink: None }]);
}

#[test]
fn an_mbr_disk_has_four_entries() {
    let mut d = inside(0);
    d.style = Style::Mbr(1);
    d.parts[0].size = 100 * GB;
    for i in 1..3 {
        let mut p = part(MB + 100 * GB * i, 100 * GB, None);
        p.kind = Kind::Special;
        d.parts.push(p);
    }
    assert_eq!(actions(&[d.clone()]), [Action::Create { shrink: None }]);
    let mut fourth = part(MB + 300 * GB, 10 * GB, None);
    fourth.kind = Kind::Special;
    d.parts.push(fourth);
    assert_eq!(actions(&[d]), []);

    // Unused space past 2 TB is out of an MBR disk's reach.
    let mut d = inside(0);
    d.style = Style::Mbr(1);
    d.parts[0].size = 2048 * GB - 2 * MB;
    d.parts[0].volume.as_mut().unwrap().free = 0;
    d.usable.1 = 4000 * GB;
    assert_eq!(actions(&[d.clone()]), []);
    d.style = Style::Gpt([0; 16]);
    assert_eq!(actions(&[d]), [Action::Create { shrink: None }]);
}

/// What was picked must still be there, unchanged, when the work starts.
#[test]
fn another_drive_is_another_target() {
    let picked = targets(&[stick(3, files())], &RULES).remove(0);
    assert!(targets(&[inside(0), stick(3, files())], &RULES).contains(&picked));
    let changes: [fn(&mut Disk); 7] = [
        |d| d.number = 4,
        |d| d.serial = "3".into(),
        |d| d.name = "Other".into(),
        |d| d.size += 1,
        |d| d.style = Style::Mbr(8),
        |d| d.parts[0].size -= 1,
        |d| d.parts[0].volume.as_mut().unwrap().contents = Contents::Files(vec!["Thesis".into()], 0),
    ];
    for (i, change) in changes.iter().enumerate() {
        let mut d = stick(3, files());
        change(&mut d);
        assert!(!targets(&[d], &RULES).contains(&picked), "change {i}");
    }
    // Windows' own folder may change meanwhile; where its partition lies may not.
    let picked = targets(&[inside(0)], &RULES).remove(0);
    let mut d = inside(0);
    d.parts[0].volume.as_mut().unwrap().contents = Contents::Files(vec!["new.txt".into()], 9);
    assert!(targets(&[d.clone()], &RULES).contains(&picked));
    d.parts[0].size -= MB;
    assert!(!targets(&[d], &RULES).contains(&picked));
}

/// Windows' answer about a disk, as it lies in memory.
fn answer(style: u32, entries: &[(u64, u64, u8, u8, [u8; 16], u64)]) -> Vec<u8> {
    let mut b = vec![0u8; 48 + 144 * entries.len()];
    b[0..4].copy_from_slice(&style.to_le_bytes());
    b[4..8].copy_from_slice(&(entries.len() as u32).to_le_bytes());
    b[8..12].copy_from_slice(&0x1234u32.to_le_bytes());
    if style == 1 {
        b[24..32].copy_from_slice(&17408u64.to_le_bytes());
        b[32..40].copy_from_slice(&(100 * GB).to_le_bytes());
    }
    for (i, (offset, size, kind, active, guid, marks)) in entries.iter().enumerate() {
        let e = &mut b[48 + 144 * i..][..144];
        e[8..16].copy_from_slice(&offset.to_le_bytes());
        e[16..24].copy_from_slice(&size.to_le_bytes());
        if style == 0 {
            (e[32], e[33]) = (*kind, *active);
        } else {
            e[32..48].copy_from_slice(guid);
            e[64..72].copy_from_slice(&marks.to_le_bytes());
        }
    }
    b
}

#[test]
fn partition_tables() {
    let no = [0; 16];
    let b = answer(
        0,
        &[
            (MB, GB, 0x07, 1, no, 0),
            (2 * GB, GB, 0x27, 0, no, 0),
            (4 * GB, 9 * GB, 0x0f, 0, no, 0),
            (0, 0, 0, 0, no, 0),
            (5 * GB, GB, 0x0c, 0, no, 0),
            (6 * GB, 3 * GB, 0x05, 0, no, 0),
        ],
    );
    let (style, parts, _, dynamic) = layout(&b, 100 * GB);
    assert_eq!((style, dynamic), (Style::Mbr(0x1234), false));
    let seen: Vec<_> = parts.iter().map(|p| (p.kind, p.active, p.logical)).collect();
    assert_eq!(seen, [(Kind::Data, true, false), (Kind::Special, false, false), (Kind::Extended, false, false), (Kind::Data, false, true)]);
    for linux in [0x82, 0x83, 0x8e, 0xee, 0xef, 0x17, 0x1c] {
        let (_, parts, ..) = layout(&answer(0, &[(MB, GB, linux, 0, no, 0)]), 100 * GB);
        assert_eq!(parts[0].kind, Kind::Special, "{linux:#x}");
    }
    // A hybrid table: its gaps may be a Linux partition that only the GPT one lists.
    let (style, parts, ..) = layout(&answer(0, &[(512, MB, 0xee, 0, no, 0), (MB, GB, 0x07, 0, no, 0)]), 100 * GB);
    assert_eq!((style, parts.len()), (Style::None, 2));
    let mut d = inside(0);
    d.parts[0].size = 100 * GB;
    d.style = style;
    assert_eq!(actions(&[d]), []);
    for at in [512, 4096] {
        let mut start = vec![0; 8192];
        assert!(!gpt_behind(&start));
        start[at..at + 8].copy_from_slice(b"EFI PART");
        assert!(gpt_behind(&start));
    }
    assert!(layout(&answer(0, &[(MB, GB, 0x42, 0, no, 0)]), 100 * GB).3, "a dynamic disk");

    // EBD0A0A2-B9E5-4433-87C0-68B6B72699C7
    let data = [0xa2, 0xa0, 0xd0, 0xeb, 0xe5, 0xb9, 0x33, 0x44, 0x87, 0xc0, 0x68, 0xb6, 0xb7, 0x26, 0x99, 0xc7];
    let b = answer(1, &[(MB, GB, 0, 0, data, 0), (2 * GB, GB, 0, 0, data, 1), (3 * GB, GB, 0, 0, data, 1 << 62), (4 * GB, GB, 0, 0, [9; 16], 0)]);
    let (style, parts, usable, dynamic) = layout(&b, 100 * GB);
    assert!(matches!(style, Style::Gpt(_)) && !dynamic);
    assert_eq!(usable, (MB, 17408 + 100 * GB));
    assert_eq!(parts.iter().map(|p| p.kind).collect::<Vec<_>>(), [Kind::Data, Kind::Special, Kind::Special, Kind::Special]);

    // Cut short, or no table at all: no partitions made up.
    assert!(layout(&b[..100], 100 * GB).1.is_empty());
    assert_eq!(layout(&answer(2, &[]), 100 * GB).0, Style::None);
    assert_eq!(layout(&[], 100 * GB).1, []);
}

#[test]
fn both_versions_are_packed() {
    let names = |p: Package| p.files().iter().map(|f| f.path).collect::<Vec<_>>();
    for p in [Package::Plain, Package::Secure] {
        assert!(names(p).contains(&r"EFI\BOOT\BOOTX64.EFI"));
        assert_eq!(names(p)[0], "Scorpions-Rebar-Games.exe");
        assert!(p.files().iter().all(|f| !f.data.is_empty()));
    }
    // The plain one is the program itself; the other starts with shim and carries the key.
    let find = |p: Package, n: &str| p.files().iter().find(|f| f.path == n).unwrap().data;
    let text = |d: &[u8], t: &str| {
        let wide: Vec<u8> = t.encode_utf16().flat_map(u16::to_le_bytes).collect();
        d.windows(wide.len()).any(|w| w == wide) || d.windows(t.len()).any(|w| w == t.as_bytes())
    };
    assert!(text(find(Package::Plain, r"EFI\BOOT\BOOTX64.EFI"), "Scorpion"));
    assert!(text(find(Package::Secure, r"EFI\BOOT\grubx64.efi"), "Scorpion"));
    assert!(text(find(Package::Secure, r"EFI\BOOT\BOOTX64.EFI"), "shim"));
    let mut left: Vec<_> = Package::Plain.leftovers().collect();
    left.sort();
    assert_eq!(left, [r"EFI\BOOT\grubx64.efi", r"EFI\BOOT\mmx64.efi", "SHIM LICENCES.txt", "scorpions-rebar.cer"]);
    assert_eq!(Package::Secure.leftovers().count(), 0);
}

#[test]
fn copying_changes_only_our_files() {
    let dir = std::env::temp_dir().join(format!("rebar-setup-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let root = format!("{}\\", dir.display());
    assert_eq!(crate::disks::contents(&root), Contents::Empty);
    std::fs::write(dir.join("mine.txt"), "mine").unwrap();
    assert_eq!(crate::disks::contents(&root), Contents::Files(vec!["mine.txt".into()], 0));
    crate::work::copy(&root, Package::Secure).unwrap();
    assert_eq!(crate::disks::contents(&root), Contents::Ours);
    crate::work::copy(&root, Package::Plain).unwrap();
    assert!(!dir.join(r"EFI\BOOT\grubx64.efi").exists() && !dir.join("scorpions-rebar.cer").exists());
    for f in Package::Plain.files() {
        assert_eq!(std::fs::read(dir.join(f.path)).unwrap(), f.data);
    }
    assert_eq!(std::fs::read_to_string(dir.join("mine.txt")).unwrap(), "mine");
    let mut all: Vec<_> = std::fs::read_dir(dir.join(r"EFI\BOOT")).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert_eq!(all, ["BOOTX64.EFI"], "no .new file is left");

    // A Linux stick with the plain version on it: Linux's own files of the same names stay.
    std::fs::write(dir.join(r"EFI\BOOT\grubx64.efi"), "linux").unwrap();
    crate::work::copy(&root, Package::Plain).unwrap();
    assert!(crate::work::copy(&root, Package::Secure).unwrap_err().contains("another system"));
    assert_eq!(std::fs::read(dir.join(r"EFI\BOOT\grubx64.efi")).unwrap(), b"linux");
    assert_eq!(std::fs::read(dir.join(r"EFI\BOOT\BOOTX64.EFI")).unwrap(), Package::Plain.files()[1].data);
    all.clear();

    // The window for the games is open: nothing is replaced, and nothing is left beside it.
    std::fs::remove_file(dir.join(r"EFI\BOOT\grubx64.efi")).unwrap();
    let boot = dir.join(r"EFI\BOOT\BOOTX64.EFI");
    std::fs::write(&boot, "older").unwrap();
    let open = std::os::windows::fs::OpenOptionsExt::share_mode(std::fs::OpenOptions::new().read(true), 1)
        .open(dir.join("Scorpions-Rebar-Games.exe"))
        .unwrap();
    assert!(crate::work::copy(&root, Package::Secure).unwrap_err().contains("Is it open?"));
    assert_eq!(std::fs::read(&boot).unwrap(), b"older");
    assert!(std::fs::read_dir(&dir).unwrap().all(|e| !e.unwrap().file_name().to_string_lossy().ends_with(".new")));
    drop(open);
    crate::work::copy(&root, Package::Secure).unwrap();
    assert!(dir.join("scorpions-rebar.cer").exists());

    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!(crate::disks::contents(&root), Contents::Unreadable, "gone is not empty");
}

#[test]
fn the_next_steps_fit_the_pc() {
    let pc = |uefi, secure_boot, old_disk, encrypted, maker: &str| Pc { uefi: Some(uefi), secure_boot, old_disk, encrypted, maker: maker.into(), laptop: false };
    let new = pc(true, false, false, false, "ASUSTeK COMPUTER INC.");
    let t = steps::next(&new, Package::Plain, true, 'E', None, None, false);
    assert!(t.contains("Scorpions-Rebar-Games.exe on the stick"));
    assert!(t.contains("press F8") && t.contains("Secure Boot stays off") && !t.contains("CSM") && !t.contains("Enroll"));
    let t = steps::next(&new, Package::Secure, true, 'E', None, None, false);
    assert!(t.contains("Turn Secure Boot ON") && t.contains("Enroll key from disk"));
    // The key on the stick is the one the steps and the stick's own text name; with the project's, this one.
    let [a, b] = crate::package::fingerprint();
    let read_me = Package::Secure.files().iter().find(|f| f.path == "READ ME FIRST.txt").unwrap().data;
    let read_me = std::str::from_utf8(read_me).unwrap();
    assert!(t.contains(&a) && t.contains(&b) && read_me.contains(&a) && read_me.contains(&b) && a.len() == 29 && b.len() == 29, "{t}");
    if crate::package::key() == update::CERTIFICATE {
        assert_eq!([a, b], ["d6 a7 e5 2c 84 6c a2 80 67 7f", "ed 4c 03 9e 1a f9 ba b5 de 8d"]);
    }
    let old = pc(false, false, true, true, "Gigabyte Technology Co., Ltd.");
    assert!(old.old_way() && !new.old_way());
    assert!(pc(true, true, true, false, "").old_way(), "started through such a stick already");
    let t = steps::next(&old, Package::Plain, false, 'D', None, None, false);
    assert!(t.contains("Scorpions-Rebar-Games.exe on D:."));
    assert!(t.contains("F12") && t.contains("Leave CSM as it is") && t.contains("recovery key") && t.contains("Not every BIOS"));
    let t = steps::next(&old, Package::Secure, true, 'D', None, None, false);
    assert!(t.contains("Turn CSM OFF") && !t.contains("the PC is as before"), "with CSM off it is not");
    assert_eq!(pc(true, false, false, false, "HP").menu_key(), Some("F9"));
    assert_eq!(pc(true, false, false, false, "Someone").menu_key(), None);
    let asus = Pc { laptop: true, ..new };
    assert_eq!(asus.menu_key(), Some("Esc"), "F8 is for ASUS' boards");
}

// AMD's setting. A registry in a file of its own: Windows' own is never touched.

const RX_580: &str = r"PCI\VEN_1002&DEV_67DF&REV_E7";
const DRIVERS: &str = r"SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}";

/// A registry with an RX 580 at 0001, an older card's left-over key at 0000, and a value of the
/// driver's own in both.
fn registry(name: &str) -> (isize, amd::Card) {
    let root = private_registry(&format!("amd-{name}"));
    amd::made_up(root, "0000", 0x6798, "Old card", r"pci\ven_1002&dev_6798");
    let card = amd::made_up(root, "0001", 0x67df, "Radeon RX 580 Series", RX_580);
    for n in ["0000", "0001"] {
        driver(root, n).set("KMD_Other", &Value::number(7)).unwrap();
    }
    (root, card)
}

fn driver(root: isize, number: &str) -> Key {
    Key::open(root, &format!("{DRIVERS}\\{number}"), true).unwrap()
}

/// The three values as they are.
fn three(root: isize, number: &str) -> Vec<Option<Value>> {
    amd::NAMES.iter().map(|n| driver(root, number).get(n).unwrap()).collect()
}

/// The card, looked at again.
fn again(root: isize, c: &amd::Card) -> amd::Card {
    amd::card(root, &c.name, &c.id, &c.key)
}

fn set(root: isize, values: &[Option<Value>]) {
    for (n, v) in amd::NAMES.iter().zip(values) {
        match v {
            Some(v) => driver(root, "0001").set(n, v).unwrap(),
            None => driver(root, "0001").remove(n).unwrap(),
        }
    }
}

/// What the values can be before: nothing, a driver's own zero, a text, one of them on already.
fn befores() -> [Vec<Option<Value>>; 4] {
    let one = || Some(Value::number(1));
    let text = Some(Value { kind: 1, data: vec![b'x', 0, 0, 0] });
    [vec![None, None, None], vec![Some(Value::number(0)), text, None], vec![one(), None, None], vec![None, one(), one()]]
}

#[test]
fn amds_setting_goes_on_and_back_to_what_was_there() {
    let (root, card) = registry("on-and-off");
    let on = vec![Some(Value::number(1)); 3];
    assert_eq!((card.state, card.name.as_str()), (State::Off, "Radeon RX 580 Series"));
    assert!(!amd::waits_for_restart(root));
    for before in befores() {
        set(root, &before);
        amd::switch(root, &[again(root, &card)], true).unwrap();
        assert_eq!((three(root, "0001"), again(root, &card).state), (on.clone(), State::On));
        assert!(amd::waits_for_restart(root));
        // Once more changes nothing, nor what is remembered.
        amd::turn_on(root, &card).unwrap();
        amd::switch(root, &[again(root, &card)], false).unwrap();
        assert_eq!((three(root, "0001"), again(root, &card).state), (before, State::Off));
        // Nothing of ours is left, the other card's key and the driver's own values are as they were.
        assert_eq!(Key::open(root, r"SOFTWARE\Scorpions Rebar", false).err(), Some(2));
        assert_eq!(three(root, "0000"), vec![None; 3]);
        for n in ["0000", "0001"] {
            assert_eq!(driver(root, n).get("KMD_Other"), Ok(Some(Value::number(7))));
        }
    }
    // Set by hand before: it shows as on, and off takes the values away.
    set(root, &on);
    let by_hand = again(root, &card);
    assert_eq!(by_hand.state, State::On);
    amd::turn_off(root, &by_hand).unwrap();
    assert_eq!(three(root, "0001"), vec![None; 3]);
}

#[test]
fn amds_setting_survives_a_try_cut_short_and_a_new_driver() {
    let (root, card) = registry("cut-short");
    let before = befores()[1].clone();
    set(root, &before);
    amd::turn_on(root, &card).unwrap();
    // As if the PC had gone off after the first value.
    let mut half = before.clone();
    half[0] = Some(Value::number(1));
    set(root, &half);
    assert_eq!(again(root, &card).state, State::Off);
    amd::turn_on(root, &card).unwrap();
    // A new driver takes the values away, and brings one of its own.
    let fresh = vec![None, Some(Value::number(0)), None];
    set(root, &fresh);
    amd::turn_on(root, &card).unwrap();
    amd::turn_off(root, &card).unwrap();
    assert_eq!(three(root, "0001"), fresh);
    set(root, &before);
    amd::turn_on(root, &card).unwrap();
    set(root, &half);
    amd::turn_on(root, &card).unwrap();
    amd::turn_off(root, &card).unwrap();
    assert_eq!(three(root, "0001"), before, "the first value's 1 was this program's own");
}

#[test]
fn amds_setting_stays_whole_when_a_write_fails() {
    let (root, card) = registry("fails");
    for before in befores() {
        for on in [true, false] {
            let mut failed = 0;
            for n in 0.. {
                set(root, &before);
                if !on {
                    amd::turn_on(root, &card).unwrap();
                }
                let was = three(root, "0001");
                failing_write(Some(n));
                let r = if on { amd::turn_on(root, &card) } else { amd::turn_off(root, &card) };
                let all_done = failing_write(None);
                if all_done {
                    r.unwrap();
                    break;
                }
                assert!(r.is_err(), "write {n} failed and nobody said so");
                assert_eq!(three(root, "0001"), was, "write {n}");
                failed += 1;
                // It works the next time, and what was there is still known.
                if on {
                    amd::turn_on(root, &card).unwrap();
                }
                amd::turn_off(root, &card).unwrap();
                assert_eq!(three(root, "0001"), before, "after write {n}");
            }
            assert!(failed >= 4, "{failed}");
        }
    }
}

#[test]
fn amds_setting_only_goes_to_the_right_card() {
    let (root, card) = registry("right-card");
    // Windows' own stand-in driver; another card's key; no key; one from somewhere else.
    let none = amd::made_up(root, "0002", 0x687f, "Microsoft Basic Display Adapter", r"PCI\CC_0300");
    let with = |key: &str| amd::Card { key: key.into(), ..card.clone() };
    let (class, display) = DRIVERS.rsplit_once('\\').unwrap();
    // Keys that say they are for this card, but not where a display driver's key is.
    for path in [format!("{DRIVERS}\\0001\\x"), format!("{class}\\{{4d36e972-e325-11ce-bfc1-08002be10318}}\\0001")] {
        let its = driver(root, "0001").get("MatchingDeviceId").unwrap().unwrap();
        Key::create(root, &path).unwrap().set("MatchingDeviceId", &its).unwrap();
    }
    let others = [format!("{display}\\0000"), format!("{display}\\0009"), String::new(), display.into(), format!("{display}\\0001\\x"), r"{4d36e972-e325-11ce-bfc1-08002be10318}\0001".into()];
    for c in others.iter().map(|k| with(k)).chain([none.clone()]) {
        assert_eq!(again(root, &c).state, State::NoDriver, "{}", c.key);
        assert!(amd::turn_on(root, &c).is_err() && amd::turn_off(root, &c).is_err(), "{}", c.key);
    }
    for n in ["0000", "0001", "0002"] {
        assert_eq!(three(root, n), vec![None; 3], "{n}");
    }
    assert!(none.name.starts_with("AMD card"), "not the stand-in's name: {}", none.name);
    assert!(Key::open(root, r"SOFTWARE\Scorpions Rebar", false).is_err());
    // Two cards: what is left to do comes first; only the one that can be set is.
    let vega = amd::made_up(root, "0003", 0x687f, "Radeon RX Vega", r"pci\ven_1002&dev_687f&subsys_0b361002");
    let both = [card.clone(), vega.clone(), none.clone()];
    let before = befores()[1].clone();
    set(root, &before);
    assert_eq!((amd::state(&both), amd::state(&[]), amd::state(&[none])), (Some(State::Off), None, Some(State::NoDriver)));
    amd::switch(root, &both, true).unwrap();
    assert_eq!((again(root, &card).state, again(root, &vega).state), (State::On, State::On));
    assert_eq!(amd::names(&both[..2]), "Radeon RX 580 Series and Radeon RX Vega");
    amd::turn_off(root, &vega).unwrap();
    assert_eq!((again(root, &card).state, again(root, &vega).state), (State::On, State::Off), "each has a note of its own");
    assert_eq!(three(root, "0003"), vec![None; 3]);
    amd::turn_off(root, &card).unwrap();
    assert_eq!(three(root, "0001"), before);
}

/// The cards that need it are the ones the program on the stick calls Polaris and Vega.
#[test]
fn the_cards_that_need_amds_setting() {
    let mut known = std::collections::BTreeSet::new();
    let source = include_str!("../../src/card.rs");
    for line in source.lines().map(str::trim).filter(|l| l.starts_with("0x") && (l.ends_with(", Polaris),") || l.ends_with(", Vega),"))) {
        for range in line.split(" => ").next().unwrap().split(" | ") {
            let n = |t: &str| u16::from_str_radix(t.trim_start_matches("0x"), 16).unwrap();
            let (from, to) = range.split_once("..=").unwrap_or((range, range));
            known.extend(n(from)..=n(to));
        }
    }
    assert!(known.len() > 100);
    for d in 0..=u16::MAX {
        assert_eq!(amd::needs(d), known.contains(&d), "{d:#x}");
    }
    assert_eq!(amd::device_of(r"pci\ven_1002&dev_67df&SUBSYS_1"), Some(0x67df));
    for other in [r"PCI\VEN_10DE&DEV_1E89&SUBSYS_1", r"PCI\VEN_1002&DEV_67", r"ROOT\DISPLAY\0000", ""] {
        assert_eq!(amd::device_of(other), None);
    }
}

#[test]
fn the_next_steps_fit_an_amd_card() {
    let pc = Pc { uefi: Some(true), secure_boot: false, old_disk: false, encrypted: false, maker: String::new(), laptop: false };
    let next = |amd| steps::next(&pc, Package::Plain, true, 'E', amd, None, false);
    assert!(next(None).contains("With an AMD card: it says") && !next(None).contains("AMD's setting"));
    let on = next(Some(State::On));
    assert!(on.contains("AMD's setting in Windows is on") && on.contains("stays on until you click \"Turn it off\"") && !on.contains("NVIDIA"));
    for (state, says) in [(State::Off, "is still off"), (State::NoDriver, "Install AMD's driver")] {
        let t = next(Some(state));
        assert!(t.contains(says) && t.contains("\"Turn it on\"") && !t.contains("stays on until"), "{t}");
    }
    // The button's words are the ones the texts speak of.
    assert_eq!([State::Off, State::On].map(|s| steps::amd("X", s).1), ["Turn it on", "Turn it off"]);
    let held = steps::next(&pc, Package::Plain, true, 'E', Some(State::Off), None, true);
    assert!(held.contains("newer than 25.3.1") && !held.contains("click \"Turn it on\""), "{held}");
}

/// A Vega on a driver after 25.3.1 does not get the three values: they stopped one real card.
#[test]
fn a_vega_on_a_new_driver_does_not_get_amds_setting() {
    assert!(!amd::too_new_for_vega("31.0.21921.1000"));
    assert!(amd::too_new_for_vega("31.0.21927.6001"));
    assert!(!amd::too_new_for_vega("31.0.23013.5003"));
    assert!(amd::vega(0x687f) && amd::vega(0x66af) && !amd::vega(0x67df));

    let root = private_registry("amd-vega-new");
    let vega = amd::made_up(root, "0001", 0x687f, "Radeon RX Vega", r"pci\ven_1002&dev_687f&subsys_0b361002");
    driver(root, "0001").set("DriverVersion", &Value { kind: 1, data: "31.0.21927.6001".encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect() }).unwrap();
    let vega = again(root, &vega);
    assert!(amd::held_back(root, &vega).is_some());
    assert!(amd::turn_on(root, &vega).is_err());
    assert!(amd::switch(root, &[vega], true).is_err());
    assert_eq!(three(root, "0001"), vec![None; 3]);

    let polaris = amd::made_up(root, "0002", 0x67df, "Radeon RX 580 Series", RX_580);
    driver(root, "0002").set("DriverVersion", &Value { kind: 1, data: "31.0.21927.6001".encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect() }).unwrap();
    let polaris = again(root, &polaris);
    assert!(amd::held_back(root, &polaris).is_none());
    amd::turn_on(root, &polaris).unwrap();
    assert_eq!(three(root, "0002"), vec![Some(Value::number(1)); 3]);
}

// A laptop's card, kept awake.

const SOUND: &str = r"HDAUDIO\FUNC_01&VEN_10DE&DEV_0092";
/// Versions of NVIDIA's sound driver: one that takes 0 for never, and one that may not.
const TAKES_0: &str = "1.4.5.7";
const NOT_0: &str = "1.4.6.6";
/// Windows' own driver for all sound parts.
const WINDOWS: (&str, &str) = (r"HDAUDIO\FUNC_01", "10.0.19041.3636");
const SOUNDS: &str = r"SYSTEM\CurrentControlSet\Control\Class\{4d36e96c-e325-11ce-bfc1-08002be10318}";

/// The sound driver's three values as they are: this program changes the first two alone.
fn times(root: isize, number: &str) -> Vec<Option<Value>> {
    let k = Key::open(root, &format!("{SOUNDS}\\{number}\\PowerSettings"), false).unwrap();
    awake::NAMES.iter().chain(&["IdlePowerState"]).map(|n| k.get(n).unwrap()).collect()
}

fn set_times(root: isize, values: &[Option<Value>]) {
    let k = Key::open(root, &format!("{SOUNDS}\\0001\\PowerSettings"), true).unwrap();
    for (n, v) in awake::NAMES.iter().chain(&["IdlePowerState"]).zip(values) {
        match v {
            Some(v) => k.set(n, v).unwrap(),
            None => k.remove(n).unwrap(),
        }
    }
}

#[test]
fn a_laptops_card_stays_awake_and_sleeps_again() {
    awake_and_asleep("awake", (SOUND, TAKES_0), 0, [4, 4]);
    awake_and_asleep("awake-newer", (SOUND, NOT_0), 604_800, [4, 4]);
    awake_and_asleep("awake-windows", WINDOWS, 0, [30, 0]);
}

fn awake_and_asleep(registry: &str, driver: (&str, &str), never: u32, plain: [u32; 2]) {
    let root = private_registry(registry);
    // The board's own sound at 0000, as on many laptops.
    awake::made_up(root, "0000", "Realtek", r"HDAUDIO\FUNC_01&VEN_10EC&DEV_0897", "6.0.9971.1");
    let card = awake::made_up(root, "0001", "NVIDIA GeForce RTX 2060", driver.0, driver.1);
    let look = || awake::card(root, &card.name, &card.id, &card.key);
    let s = |n| Some(awake::seconds(n));
    assert_eq!((card.state, awake::seconds(4)), (State::Off, Value { kind: 3, data: vec![4, 0, 0, 0] }));
    assert_eq!((card.windows, times(root, "0001")), (driver == WINDOWS, vec![s(plain[0]), s(plain[1]), None]));
    let realtek = times(root, "0000");
    // As the driver comes, with times of somebody's own, half done, and without any.
    for before in [vec![s(plain[0]), s(plain[1]), s(3)], vec![s(30), s(300), s(3)], vec![s(0), s(4), s(3)], vec![None, None, None]] {
        set_times(root, &before);
        awake::switch(root, &[look()], true).unwrap();
        assert_eq!((times(root, "0001"), look().state), (vec![s(never), s(never), before[2].clone()], State::On));
        awake::switch(root, &[look()], true).unwrap();
        awake::switch(root, &[look()], false).unwrap();
        assert_eq!((times(root, "0001"), look().state), (before, State::Off));
        assert_eq!(Key::open(root, r"SOFTWARE\Scorpions Rebar", false).err(), Some(2), "nothing of ours is left");
        // Every write can fail: then it is as it was, or it says what is wrong.
        for on in [true, false] {
            for n in 0.. {
                let was = times(root, "0001");
                failing_write(Some(n));
                let r = awake::switch(root, &[look()], on);
                if failing_write(None) {
                    r.unwrap();
                    break;
                }
                assert!(r.is_err() && times(root, "0001") == was, "write {n}");
            }
        }
        assert_eq!(times(root, "0000"), realtek);
    }
    // Set by hand or by another tool before: off is then what the driver comes with.
    set_times(root, &[s(never), s(never), s(3)]);
    assert_eq!(look().state, State::On);
    awake::switch(root, &[look()], false).unwrap();
    assert_eq!(times(root, "0001"), [s(plain[0]), s(plain[1]), s(3)]);
}

/// NVIDIA's driver is installed over Windows' own, or taken out again, while the setting is on: what was
/// noted of the one never gets into the other.
#[test]
fn the_note_of_another_sound_driver_counts_for_nothing() {
    let s = |n| Some(awake::seconds(n));
    let drivers = [(WINDOWS, [30, 0], 0), ((SOUND, TAKES_0), [4, 4], 0), ((SOUND, NOT_0), [4, 4], 604_800)];
    for (i, (old, ..)) in drivers.iter().enumerate() {
        for (k, (new, plain, never)) in drivers.iter().enumerate().filter(|(k, _)| (*k == 0) != (i == 0)) {
            let root = private_registry(&format!("awake-other-{i}{k}"));
            let install = |d: &(&str, &str)| awake::made_up(root, "0001", "RTX", d.0, d.1);
            let look = |c: &awake::Card| awake::card(root, &c.name, &c.id, &c.key);
            for by_hand in [false, true] {
                awake::switch(root, &[install(old)], true).unwrap();
                let c = install(new);
                assert_eq!((c.state, c.windows, times(root, "0001")), (State::Off, k == 0, vec![s(plain[0]), s(plain[1]), None]));
                if by_hand {
                    set_times(root, &[s(*never), s(*never), None]);
                } else {
                    awake::switch(root, std::slice::from_ref(&c), true).unwrap();
                }
                assert_eq!((look(&c).state, times(root, "0001")), (State::On, vec![s(*never), s(*never), None]));
                awake::switch(root, &[look(&c)], false).unwrap();
                assert_eq!(times(root, "0001"), [s(plain[0]), s(plain[1]), None], "{old:?} {new:?} {by_hand}");
                assert_eq!(Key::open(root, r"SOFTWARE\Scorpions Rebar", false).err(), Some(2), "nothing of ours is left");
            }
        }
    }
}

/// 1.4.6.3 is said to ignore a 0, so from 1.4.6 on it is a week, and with a version nobody can read.
#[test]
fn a_newer_sound_driver_gets_a_long_time() {
    for old in ["1.3.40.14", "1.4.3.2", "1.4.5.0", TAKES_0] {
        assert_eq!(awake::never(old), awake::seconds(0), "{old}");
    }
    for new in ["1.4.6", "1.4.6.0", "1.4.6.3", NOT_0, "1.4.10.1", "1.5.0.0", "2.0.0.0", "", "1.4.x.7", "1,4,5,7"] {
        assert_eq!(awake::never(new), Value { kind: 3, data: vec![0x80, 0x3a, 0x09, 0] }, "{new}");
    }
    // The person updates the driver: its installer writes its own times, and then the setup sees that.
    let root = private_registry("awake-update");
    let old = awake::made_up(root, "0001", "RTX", SOUND, TAKES_0);
    let s = |n| Some(awake::seconds(n));
    awake::switch(root, &[old], true).unwrap();
    assert_eq!(times(root, "0001"), [s(0), s(0), None]);
    let new = awake::made_up(root, "0001", "RTX", SOUND, NOT_0);
    assert_eq!((new.state, times(root, "0001")), (State::Off, vec![s(4), s(4), None]));
    let look = || awake::card(root, &new.name, &new.id, &new.key);
    awake::switch(root, &[look()], true).unwrap();
    assert_eq!((look().state, times(root, "0001")), (State::On, vec![s(604_800), s(604_800), None]));
    awake::switch(root, &[look()], false).unwrap();
    assert_eq!(times(root, "0001"), [s(4), s(4), None]);
    // A 0 that somebody set by hand does not count there, and "Let it sleep" puts back exactly that.
    set_times(root, &[s(0), s(0), None]);
    assert_eq!(look().state, State::Off);
    awake::switch(root, &[look()], true).unwrap();
    assert_eq!(look().state, State::On);
    awake::switch(root, &[look()], false).unwrap();
    assert_eq!(times(root, "0001"), [s(0), s(0), None]);
}

/// "Stays awake" is only said when the setting counts already and Windows says that the card is awake.
#[test]
fn whether_it_is_really_awake() {
    use awake::Now;
    let root = private_registry("awake-now");
    let card = awake::made_up(root, "0001", "RTX", SOUND, NOT_0);
    let look = || awake::card(root, &card.name, &card.id, &card.key);
    let now = |sleeps: bool| awake::now_with(root, &[look()], |id| id == card.id && sleeps);
    // For a start by itself, Windows has to say it: if it says nothing, that is not enough.
    let surely = || [Some(true), None, Some(false)].map(|s| awake::surely_with(root, &[look()], |_| s));
    let not = [Some(false); 3];
    assert_eq!(surely(), not);
    assert_eq!((now(true), now(false)), (Some(Now::Off), Some(Now::Off)));
    awake::switch(root, &[look()], true).unwrap();
    assert_eq!((now(true), now(false)), (Some(Now::Waits), Some(Now::Waits)), "it sleeps until the restart");
    assert_eq!(surely(), not);
    crate::setting::restarted(root);
    assert_eq!((now(true), now(false)), (Some(Now::Asleep { windows: false }), Some(Now::Awake)));
    assert_eq!(surely(), [Some(false), Some(false), Some(true)]);
    awake::switch(root, &[look()], false).unwrap();
    crate::setting::restarted(root);
    assert_eq!((now(true), now(false)), (Some(Now::Off), Some(Now::Off)));
    assert_eq!((awake::now(root, &[]), awake::surely(root, &[])), (None, None));
    let card = awake::made_up(root, "0002", "RTX", WINDOWS.0, WINDOWS.1);
    awake::switch(root, &[card.clone()], true).unwrap();
    crate::setting::restarted(root);
    let card = awake::card(root, &card.name, &card.id, &card.key);
    assert_eq!([true, false].map(|sleeps| awake::now_with(root, &[card.clone()], |_| sleeps)), [Some(Now::Asleep { windows: true }), Some(Now::Awake)]);
    // A part that is not there: Windows says nothing, and nobody is told that it sleeps.
    assert_eq!(crate::setting::asleep(&card.id), None);
}

#[test]
fn only_the_cards_sound_driver_is_changed() {
    let root = private_registry("awake-right-card");
    let mut wrong = vec![
        awake::made_up(root, "0000", "", r"HDAUDIO\FUNC_01&VEN_10EC&DEV_0897", TAKES_0),
        awake::made_up(root, "0001", "", r"HDAUDIO\FUNC_02", TAKES_0),
    ];
    let right = awake::made_up(root, "0002", "RTX", SOUND, TAKES_0);
    for key in ["", r"{4d36e96c-e325-11ce-bfc1-08002be10318}", r"{4d36e96c-e325-11ce-bfc1-08002be10318}\0009", r"{4d36e968-e325-11ce-bfc1-08002be10318}\0002"] {
        wrong.push(awake::Card { key: key.into(), ..right.clone() });
    }
    wrong.push(awake::Card { id: r"HDAUDIO\FUNC_01&VEN_10EC&DEV_0897\1".into(), ..right.clone() });
    // Windows' own driver, but for the board's sound.
    let board = awake::made_up(root, "0003", "", WINDOWS.0, WINDOWS.1);
    assert_eq!(board.state, State::Off);
    wrong.push(awake::Card { id: r"HDAUDIO\FUNC_01&VEN_10EC&DEV_0897\1".into(), ..board });
    let all = ["0000", "0001", "0002", "0003"];
    let before: Vec<_> = all.map(|n| times(root, n)).into();
    for c in &wrong {
        assert_eq!(awake::card(root, &c.name, &c.id, &c.key).state, State::NoDriver, "{c:?}");
        for state in [State::On, State::Off] {
            let c = awake::Card { state, ..c.clone() };
            assert!(awake::switch(root, &[c.clone()], state == State::Off).is_err(), "{c:?}");
        }
    }
    assert_eq!(all.map(|n| times(root, n)).to_vec(), before);
    // The cards: every one of NVIDIA's that the program on the stick knows, and none before them.
    let mut known = 0;
    let source = include_str!("../../src/card.rs");
    for line in source.lines().map(str::trim).filter(|l| l.starts_with("0x") && [", Strap),", ", Native),"].iter().any(|e| l.ends_with(e)) || l.contains("=> \"GP1") || l.contains("=> \"GV1")) {
        for d in line.split(" => ").next().unwrap().split("..=") {
            assert!(awake::needs(&format!("PCI\\VEN_10DE&DEV_{}&SUBSYS_1", d.trim_start_matches("0x"))), "{line}");
            known += 1;
        }
    }
    assert!(known >= 52, "{known}");
    for other in [r"PCI\VEN_10DE&DEV_17C8&SUBSYS_1", r"PCI\VEN_10DE&DEV_15F8", r"PCI\VEN_1002&DEV_73DF", r"PCI\VEN_10DE&DEV_1", ""] {
        assert!(!awake::needs(other), "{other}");
    }
}

#[test]
fn the_next_steps_fit_a_laptop() {
    use awake::Now;
    let pc = |laptop| Pc { uefi: Some(true), secure_boot: true, old_disk: false, encrypted: false, maker: "Razer".into(), laptop };
    let next = |laptop, awake| steps::next(&pc(laptop), Package::Secure, true, 'E', None, awake, false);
    assert!(!next(false, None).contains("laptop") && !next(false, None).contains("awake"));
    // No setting to offer: an AMD card, or a laptop that hides the sound part of NVIDIA's.
    assert!(next(true, None).contains("leave the lid open") && next(true, None).contains("cannot keep this card awake. It is better to press N for now"));
    for now in [Now::Off, Now::Waits, Now::Awake, Now::Asleep { windows: false }, Now::Asleep { windows: true }] {
        assert!(!next(true, Some(now)).contains("cannot keep this card awake"), "{now:?}");
    }
    // A start by itself is only for a card that stays awake; and a laptop may lack the setting.
    let states = [None, Some(Now::Off), Some(Now::Waits), Some(Now::Awake), Some(Now::Asleep { windows: false }), Some(Now::Asleep { windows: true })];
    for (laptop, awake) in [(false, None)].into_iter().chain(states.map(|s| (true, s))) {
        let t = next(laptop, awake);
        assert!(t.contains("click \"Try it\"") == (!laptop || matches!(awake, Some(Now::Waits | Now::Awake))) && t.contains("No such setting, as on many laptops?") == laptop && t.contains("No such setting? Go on without it") != laptop && t.contains("hold Shift"), "{t}");
    }
    assert!(next(true, Some(Now::Off)).contains("click \"Keep it awake\"") && !next(true, Some(Now::Off)).contains("stays awake"));
    assert!(next(true, Some(Now::Waits)).contains("press N the first time"));
    assert!(!next(true, Some(Now::Awake)).contains("press N the first time"));
    for now in [Now::Waits, Now::Awake] {
        assert!(next(true, Some(now)).contains("stays awake until you click \"Let it sleep\""));
    }
    for (windows, press) in [(false, "Press N for now"), (true, "Press N until then")] {
        let asleep = next(true, Some(Now::Asleep { windows }));
        let line = steps::awake("X", Now::Asleep { windows }).0;
        assert!(asleep.contains(press) && !asleep.contains("stays awake") && !line.contains("awake"));
        assert!(asleep.contains("\"HD Audio Driver\"") == windows && line.contains("HD Audio driver") == windows);
        // What is known of it, and what is not.
        let question = awake::question("X", true, windows);
        assert!(question.contains("Nobody has tried that") == windows && question.contains("a first laptop") != windows, "{question}");
    }
    assert_eq!([Now::Off, Now::Waits, Now::Awake, Now::Asleep { windows: true }].map(|n| steps::awake("X", n).1), ["Keep it awake", "Let it sleep", "Let it sleep", "Let it sleep"]);
    assert!(awake::question("X", true, false).contains("battery") && awake::question("X", false, false).contains("blue screen"));
}

// Newer versions.

/// A key made for one test: it lives in memory only.
struct Maker(HANDLE);

#[link(name = "bcrypt")]
unsafe extern "system" {
    fn BCryptGenerateKeyPair(algorithm: usize, key: *mut HANDLE, bits: u32, flags: u32) -> i32;
    fn BCryptFinalizeKeyPair(key: HANDLE, flags: u32) -> i32;
    fn BCryptSignHash(key: HANDLE, padding: *const *const u16, hash: *const u8, len: u32, out: *mut u8, room: u32, done: *mut u32, flags: u32) -> i32;
}

impl Maker {
    fn new() -> Maker {
        let mut key = std::ptr::null_mut();
        // 0xe1: Windows' RSA.
        assert_eq!(unsafe { BCryptGenerateKeyPair(0xe1, &mut key, 2048, 0) }, 0);
        assert_eq!(unsafe { BCryptFinalizeKeyPair(key, 0) }, 0);
        Maker(key)
    }

    fn list(&self, text: &str) -> Vec<u8> {
        let (hash, name) = (update::sha256(text.as_bytes()).unwrap(), wide("SHA256"));
        let (mut out, mut done) = ([0u8; 256], 0);
        assert_eq!(unsafe { BCryptSignHash(self.0, &name.as_ptr(), hash.as_ptr(), 32, out.as_mut_ptr(), 256, &mut done, 2) }, 0);
        let hex: String = out[..done as usize].iter().map(|b| format!("{b:02x}")).collect();
        format!("{text}signature {hex}\n").into_bytes()
    }
}

fn list_text(version: &str, games: &[u8], setup: &[u8]) -> String {
    let line = |name: &str, d: &[u8]| {
        let hex: String = update::sha256(d).unwrap().iter().map(|b| format!("{b:02x}")).collect();
        format!("{name} {} {hex}\n", d.len())
    };
    format!("Scorpion's Rebar update 1\nversion {version}\n{}{}", line("Games", games), line("Setup", setup))
}

#[test]
fn only_what_the_project_signed_is_taken() {
    let maker = Maker::new();
    // `Maker` and `Key` are one key: Windows takes it back when the test ends.
    let key = std::mem::ManuallyDrop::new(update::Key(maker.0));
    let good = maker.list(&list_text("2.0.1", b"games", b"the setup"));
    for (program, data) in [(Program::Games, &b"games"[..]), (Program::Setup, b"the setup")] {
        let o = update::read(&good, &key, program).unwrap();
        assert_eq!((o.program, o.version, o.size), (program, Version::new([2, 0, 1]), data.len()));
        assert!(o.is(data) && !o.is(b"gamez") && !o.is(b"") && !o.is(b"games and more"));
    }
    // A test is for those who ask for it: signed or not, nobody is offered one.
    assert!(update::read(&maker.list(&list_text("2.0.1-test.1", b"games", b"the setup")), &key, Program::Games).is_none());
    // One other bit anywhere, a byte less or more, or lines that somebody added.
    for i in 0..good.len() {
        for bit in [1, 0x20] {
            let mut bad = good.clone();
            bad[i] ^= bit;
            // Only the case of a letter in the signature's own digits means the same.
            let same = bad.eq_ignore_ascii_case(&good) && i > good.len() - 514;
            assert_eq!(update::read(&bad, &key, Program::Games).is_some(), same, "byte {i}: {:?}", bad[i] as char);
        }
        assert!(update::read(&good[..i], &key, Program::Setup).is_none(), "cut at {i}");
    }
    let text = String::from_utf8(good.clone()).unwrap();
    for bad in [
        format!("{text}Games 1 00\n"),
        format!("{text}\n"),
        text.replace("version", "x\nversion"),
        text.replace('\n', "\r\n"),
        format!("\nsignature {text}"),
    ] {
        assert!(update::read(bad.as_bytes(), &key, Program::Games).is_none(), "{bad}");
    }
    // Signed by somebody else; and the real key has not signed this one either.
    let other = std::mem::ManuallyDrop::new(update::Key(Maker::new().0));
    assert!(update::read(&good, &other, Program::Games).is_none());
    let real = update::Key::of_certificate(update::CERTIFICATE).unwrap();
    assert!(update::read(&good, &real, Program::Games).is_none());
    assert!(update::Key::of_certificate(b"no certificate").is_none());
    // Signed, but not a list this program understands.
    let hash = "0".repeat(64);
    for text in [
        String::new(),
        "Scorpion's Rebar update 2\nversion 2.0.0\n".into(),
        "Scorpion's Rebar update 1\nversion 2.0\nGames 5 00\n".into(),
        format!("Scorpion's Rebar update 1\nversion 2.0.0\nSetup 5 {hash}\n"),
        format!("Scorpion's Rebar update 1\nversion 2.0.0\nGames 0 {hash}\n"),
        format!("Scorpion's Rebar update 1\nversion 2.0.0\nGames 99999999999 {hash}\n"),
        format!("Scorpion's Rebar update 1\nversion 2.0.0\nGames 5 {hash}00\n"),
        format!("Scorpion's Rebar update 1\nversion 2.0.0\nGames 5 {}zz\n", &hash[2..]),
    ] {
        assert!(update::read(&maker.list(&text), &key, Program::Games).is_none(), "{text}");
    }
}

#[test]
fn versions_are_compared_as_numbers() {
    let v = |t| Version::read(t).unwrap();
    assert!(v("1.10.0") > v("1.9.9") && v("2.0.0") > v("1.99.99") && v("1.8.0") == v("1.8.0") && v("1.8.1") > v("1.8.0"));
    // A test comes before the version it is for, and after the one before that.
    let order = ["1.9.0", "1.9.1-test.1", "1.9.1-test.2", "1.9.1-test.10", "1.9.1", "1.9.2-test.1", "1.9.2"].map(v);
    assert!(order.is_sorted_by(|a, b| a < b), "{order:?}");
    assert_eq!(order.map(|v| v.to_string())[2..5], ["1.9.1-test.2", "1.9.1-test.10", "1.9.1"]);
    for bad in ["1.9.1-test", "1.9.1-test.", "1.9.1-test.x", "1.9.1-test.1.2", "1.9.1-test.1-test.2", "1.9.1-beta.1", "1.9-test.1", "-test.1", "1.9.1-test.4294967295"] {
        assert_eq!(Version::read(bad), None, "{bad}");
    }
    for bad in ["", "1", "1.2", "1.2.3.4", "1.2.x", "1.2.-3", "1.2.+3", " 1.2.3", "1.2.3 ", "1..3", "1.2.99999999999", "v1.2.3"] {
        assert_eq!(Version::read(bad), None, "{bad}");
    }
    assert_eq!(Version::mine().to_string(), env!("CARGO_PKG_VERSION"));
}

/// A folder for one test, empty.
fn folder(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("rebar-setup-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn names(dir: &std::path::Path) -> Vec<String> {
    let mut all: Vec<_> = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
    all.sort();
    all
}

#[test]
fn the_new_program_takes_the_place_of_the_old_one() {
    let dir = folder("place");
    let me = dir.join("Mine.exe");
    let read = || std::fs::read(&me).unwrap();
    std::fs::write(&me, "old").unwrap();
    // What a try left that was cut short is no hindrance.
    std::fs::write(dir.join("Mine.exe.new-version"), "half").unwrap();
    std::fs::write(dir.join("Mine.exe.old-version"), "older").unwrap();
    let placed = update::place(&me, b"new").unwrap();
    assert_eq!((read(), names(&dir)), (b"new".to_vec(), vec!["Mine.exe".to_string(), "Mine.exe.old-version".into()]));
    // Until it is started nobody can put anything else there.
    assert!(std::fs::write(&me, "bad").is_err() && std::fs::remove_file(&me).is_err() && std::fs::rename(&me, dir.join("x")).is_err());
    assert!(std::fs::rename(&dir, dir.with_extension("away")).is_err());
    // "new" is no program, so Windows does not start it: the old one is back.
    assert!(placed.start().unwrap_err().contains("did not start"));
    assert_eq!((read(), names(&dir)), (b"old".to_vec(), vec!["Mine.exe".to_string()]));

    // Somebody has the file open: nothing is changed, and nothing is left beside it.
    let open = std::os::windows::fs::OpenOptionsExt::share_mode(std::fs::OpenOptions::new().read(true), 1).open(&me).unwrap();
    assert!(update::place(&me, b"new").unwrap_err().contains("could not be replaced"));
    drop(open);
    assert_eq!((read(), names(&dir)), (b"old".to_vec(), vec!["Mine.exe".to_string()]));
    // The older one still runs from an update before: it stays.
    let before = dir.join("Mine.exe.old-version");
    std::fs::write(&before, "older").unwrap();
    let open = std::os::windows::fs::OpenOptionsExt::share_mode(std::fs::OpenOptions::new().read(true), 1).open(&before).unwrap();
    assert!(update::place(&me, b"new").is_err());
    drop(open);
    assert_eq!((read(), std::fs::read(&before).unwrap()), (b"old".to_vec(), b"older".to_vec()));
    std::fs::remove_dir_all(&dir).unwrap();
}

/// With a real program that is running, as this one is then.
#[test]
fn a_running_program_can_be_replaced() {
    let dir = folder("running");
    let me = dir.join("ping.exe");
    let ping = std::fs::read(format!(r"{}\ping.exe", system_folder())).unwrap();
    std::fs::write(&me, &ping).unwrap();
    let mut old = std::process::Command::new(&me).args(["-n", "30", "127.0.0.1"]).stdout(std::process::Stdio::null()).spawn().unwrap();
    assert!(std::fs::write(&me, "x").is_err(), "it does not run");
    // The new one: the same program with something behind it, which Windows does not mind.
    let new = [&ping[..], b"new"].concat();
    update::place(&me, &new).unwrap().start().unwrap();
    assert!(old.try_wait().unwrap().is_none(), "the old one goes on until it ends by itself");
    old.kill().unwrap();
    old.wait().unwrap();
    assert!(std::fs::read(&me).unwrap() == new);
    // The new one ends at once, as it does not know the word it is started with.
    std::thread::sleep(std::time::Duration::from_millis(500));
    std::fs::remove_dir_all(&dir).unwrap();
}

/// The version and the kind of an older stick, by the first line of its READ ME FIRST.txt.
#[test]
fn an_older_stick_is_seen() {
    let of = |t: &str| Package::on_stick(t.as_bytes());
    assert_eq!(of("SCORPION'S REBAR 1.0.0\r\nResizable"), Some((Version::new([1, 0, 0]), Package::Plain)));
    assert_eq!(of("SCORPION'S REBAR 1.5.0, FOR PCS WITH SECURE BOOT ON\n"), Some((Version::new([1, 5, 0]), Package::Secure)));
    for no in ["", "SCORPION'S REBAR\n1.0.0", "SCORPION'S REBAR x", "Something else 1.0.0", "\nSCORPION'S REBAR 1.0.0"] {
        assert_eq!(of(no), None, "{no}");
    }
    // Those this setup puts there are its own version, each of its kind.
    for p in [Package::Plain, Package::Secure] {
        let text = p.files().iter().find(|f| f.path == "READ ME FIRST.txt").unwrap().data;
        assert_eq!(Package::on_stick(text), Some((Version::mine(), p)));
    }
    assert!(steps::older('E', "1.5.0", "1.9.0").contains("UEFI"));
}

// The languages.

/// Every `t!("...")` in the setup and in the Games program, as the program sees it.
fn texts_in_the_code() -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    for folder in ["src", "../games/src"] {
        for file in std::fs::read_dir(format!("{}/{folder}", env!("CARGO_MANIFEST_DIR"))).unwrap() {
            let path = file.unwrap().path();
            if path.ends_with("tests.rs") || path.is_dir() {
                continue;
            }
            let code = std::fs::read_to_string(&path).unwrap().replace("\r\n", "\n");
            let code: Vec<&str> = code.lines().filter(|l| !l.trim_start().starts_with("//")).collect();
            let code = code.join("\n");
            for (at, _) in code.match_indices("t!(") {
                // Not the end of `format!(` or `assert!(`.
                if code[..at].ends_with(|c: char| c.is_alphanumeric() || c == '_') {
                    continue;
                }
                let Some(rest) = code[at + 3..].trim_start().strip_prefix('"') else { continue };
                let (mut text, mut chars) = (String::new(), rest.chars());
                loop {
                    match chars.next().unwrap() {
                        '"' => break,
                        '\\' => match chars.next().unwrap() {
                            'n' => text.push('\n'),
                            '"' => text.push('"'),
                            c => panic!("\\{c} in a text of {}", path.display()),
                        },
                        c => text.push(c),
                    }
                }
                found.insert(text);
            }
        }
    }
    found
}

/// `{0}` and so on in a text, and its other numbers.
fn numbers(text: &str) -> (BTreeSet<String>, BTreeSet<String>) {
    let (mut places, mut others) = (BTreeSet::new(), BTreeSet::new());
    let mut rest = text;
    while let Some(at) = rest.find(|c: char| c.is_ascii_digit()) {
        let end = rest[at..].find(|c: char| !c.is_ascii_digit()).map_or(rest.len(), |n| at + n);
        let place = rest[..at].ends_with('{') && rest[end..].starts_with('}');
        if place { &mut places } else { &mut others }.insert(rest[at..end].to_string());
        rest = &rest[end..];
    }
    (places, others)
}

#[test]
fn every_text_is_in_every_language() {
    let code = texts_in_the_code();
    assert!(code.len() > 250, "{}", code.len());
    for l in &LANGS[1..] {
        let mut seen = BTreeSet::new();
        for (en, text) in parse(l.file(), l.code()) {
            assert!(code.contains(&en), "{}: no such text in the program: {en}", l.code());
            assert!(seen.insert(en.clone()), "{}: there twice: {en}", l.code());
            assert!(!text.is_empty() && text.trim() == text, "{}: {en}", l.code());
        }
        let missing: Vec<&String> = code.difference(&seen).collect();
        assert!(missing.is_empty(), "{} lacks: {missing:#?}", l.code());
        // Each `en:` line has its pair, so none was lost to a slip of the pen.
        assert_eq!(l.file().lines().filter(|t| t.starts_with("en: ")).count(), seen.len(), "{}", l.code());
    }
}

/// What a translation must not lose: what the program puts in, numbers, line breaks, and names.
#[test]
fn the_translations_keep_the_facts() {
    let names = [
        "Scorpion's Rebar", "Secure Boot", "BIOS", "CSM", "Above 4G Decoding", "BitLocker", "USB", "FAT32", "UEFI:", "NVIDIA", "AMD", "AMD Software",
        "Smart Access Memory", "Resizable BAR", "GPU-Z", "Advanced", "Ctrl+Alt+B", "Windows", "VSync", "fps", "ProgramData", "bcdboot", "diskpart", "Windows Boot Manager",
        "Scorpions-Rebar-Games.exe", "scorpions-rebar.cer", "scorpions-rebar-games.txt", "READ ME FIRST.txt", "account.microsoft.com/devices/recoverykey",
        "RX 400", "RX 500", "RX Vega", "Radeon VII", ".exe",
        // NVIDIA's installer, by its English words; and the blue screens speak English.
        "HD Audio", "\"Custom\"", "\"HD Audio Driver\"",
        "Security Violation", "Press any key", "Enroll key from disk", "View key 0", "\"Continue\"", "\"No\"", "\"Yes\"", "\"Reboot\"", "Enter", "Shift", "F12", "F11", "F8", "F9",
    ];
    // What a button is called in a text, and what stands on it.
    let buttons = [
        ("Find the best", "Find the best"), ("\"Turn it on\"", "Turn it on"), ("\"Turn it off\"", "Turn it off"), ("\"Keep it awake\"", "Keep it awake"), ("\"Let it sleep\"", "Let it sleep"), ("\"Try it\"", "Try it"), ("\"Take it out\"", "Take it out"), ("\"Look again\"", "Look again"), ("Undo everything", "Undo everything"),
        ("ress Stop", "Stop"), ("Use Copy", "Copy"), ("set it to Off", "Off"), ("On: as", "On"), ("and Full:", "Full"), ("On. Not", "On"), ("Off. NVIDIA", "Off"),
        ("Off, although", "Off"), ("These stay off", "Off"),
    ];
    let mut faults = Vec::new();
    for l in &LANGS[1..] {
        let all: HashMap<String, String> = parse(l.file(), l.code()).into_iter().collect();
        for (en, text) in &all {
            let mut wrong = |what: &str| faults.push(format!("{}: {what}: {en:?}: {text:?}", l.code()));
            if numbers(en) != numbers(text) {
                wrong("another number or {0}");
            }
            if en.matches('\n').count() != text.matches('\n').count() {
                wrong("another number of new lines");
            }
            for name in names.iter().filter(|n| en.contains(**n)) {
                // A quoted name takes the language's own marks, and "USB stick" is one word in some.
                if !text.contains(name.trim_matches('"')) && !(*name == "USB" && ["U 盘", "endrive", "лешк"].iter().any(|s| text.contains(s))) {
                    wrong(name);
                }
            }
            for (said, button) in buttons.iter().filter(|b| en.contains(b.0)) {
                if !text.contains(&all[*button]) {
                    wrong(&format!("the button {said:?} has another name"));
                }
            }
            if en.contains("Performance, Tuning") && !text.contains("(Performance > Tuning)") {
                wrong("AMD's own words for its menu");
            }
        }
        for b in ["Turn it on", "Turn it off"] {
            assert!(all[&format!("{b} for all games")].starts_with(&all[b]), "{}: {b}", l.code());
        }
        assert_ne!(all["Close"], all["Turn it off"], "{}", l.code());
    }
    assert!(faults.is_empty(), "{faults:#?}");
}

#[test]
fn a_language_is_found_and_filled_in() {
    for (id, l) in [
        (0x0409, Lang::English), (0x0407, Lang::English), (0x0804, Lang::Chinese), (0x1004, Lang::Chinese), (0x0404, Lang::English), (0x0c04, Lang::English),
        (0x0c0a, Lang::Spanish), (0x080a, Lang::Spanish), (0x0416, Lang::Portuguese), (0x0816, Lang::Portuguese), (0x0419, Lang::Russian), (0x041f, Lang::Turkish),
        (0x040c, Lang::French), (0x0c0c, Lang::French), (0x0411, Lang::Japanese), (0x040e, Lang::Hungarian),
    ] {
        assert_eq!(Lang::of_windows(id), l, "{id:#x}");
    }
    assert!(LANGS.iter().all(|l| Lang::of_code(l.code()) == Some(*l) && LANGS[*l as usize] == *l) && Lang::of_code("").is_none());
    assert_eq!(lang::fill("{1} and {0}, {0}", &[&"a{1}", &7]), "7 and a{1}, a{1}");
    assert_eq!(lang::fill("{2} {x} { {0}", &[&1]), "{2} {x} { 1");
    // A text that a language lacks is in English, and what is no pair does no harm.
    assert_eq!(parse("# en: x\nen: a\nen: b\nes: B\\nC \nes: D\n\nen: e\n", "es"), [("b".to_string(), "B\nC".to_string())]);
    lang::set(Lang::Spanish);
    assert_eq!(lang::text("Close"), "Cerrar");
    assert_eq!(lang::text("no such text"), "no such text");
}

/// The question before a stick is erased says so in every language, with what is on it, and never twice.
#[test]
fn the_warning_is_there_in_every_language() {
    for l in LANGS {
        lang::set(l);
        let t = &targets(&[stick(3, files())], &RULES)[0];
        let (text, risky) = steps::question(t);
        assert!(risky && text.contains("Photos") && text.contains("Stick") && text.contains("29 GB") && text.contains('3'), "{text}");
        let erased = lang::text("The whole stick is ERASED.");
        assert!(t.detail.starts_with(erased) && !text.contains(erased), "{text}");
        // The words of Windows' own button in that language.
        let yes = ["click Yes", "点击“是”", "en «Sí»", "em “Sim”", "«Да»", "“Evet”", "sur «\u{a0}Oui\u{a0}»", "「はい」をクリック", "az „Igen” gombra"][l as usize];
        let gone = ["cannot be brought back", "无法恢复", "no se podrá recuperar", "não poderá ser recuperado", "без возможности восстановления", "geri getirilemez", "ne pourra pas être récupéré", "元に戻せません", "nem hozható vissza"][l as usize];
        assert!(text.contains(yes) && text.contains(gone), "{text}");
    }
}

/// Every text has the room it needs in the window.
#[test]
fn the_texts_fit_the_window() {
    let mut wrong = Vec::new();
    for l in LANGS {
        lang::set(l);
        let (plain, bold) = (font(13, 400, l.font()), font(15, 600, l.font()));
        let mut fits = |what: &str, text: &str, (w, h): (i32, i32)| {
            let needs = room(plain, text, Some(w)).1;
            if needs > h {
                wrong.push(format!("{} {what}: {needs} of {h}: {text}", l.code()));
            }
        };
        let more = lang::more();
        for bits in 0..8 {
            let pc = Pc { uefi: Some(true), secure_boot: bits & 1 != 0, old_disk: bits & 2 != 0, encrypted: bits & 4 != 0, maker: String::new(), laptop: false };
            fits("about", &steps::about(&pc), (steps::ABOUT_ROOM.0, steps::ABOUT_ROOM.1 + more));
        }
        for nothing in [false, true] {
            fits("hint", &steps::hint(nothing), (steps::HINT_ROOM.0, steps::HINT_ROOM.1 + more));
        }
        let button = |text: &str, least: i32| least.max(room(plain, text, None).0 + 23);
        for state in [State::On, State::Off, State::NoDriver] {
            let (text, b) = steps::amd("Radeon RX 580 Series", state);
            fits("amd", &text, (580 - 16 - button(b, 100), steps::AMD_ROOM.1));
        }
        for now in [awake::Now::Off, awake::Now::Waits, awake::Now::Awake, awake::Now::Asleep { windows: false }, awake::Now::Asleep { windows: true }] {
            let (text, b) = steps::awake("NVIDIA GeForce RTX 2080 with Max-Q Design", now);
            fits("awake", &text, (580 - 16 - button(b, 100), steps::AMD_ROOM.1));
        }
        for b in boot::every_boot() {
            let (text, b) = steps::boot(&b);
            fits("boot", &text, (580 - 16 - button(b, 100), steps::AMD_ROOM.1));
        }
        let status = (steps::STATUS_ROOM.0, steps::STATUS_ROOM.1 + more);
        for a in [None, Some(Action::Stick { size: 0 }), Some(Action::Create { shrink: None }), Some(Action::Update { letter: 'E' }), Some(Action::Fill { letter: 'E' })] {
            fits("status", steps::status(a.as_ref()), status);
        }
        for text in texts_in_the_code().iter().filter(|t| t.ends_with("...")) {
            let text = l.texts().get(text).unwrap_or(text);
            fits("status", &lang::fill(text, &[&"512", &"C", &"Smart"]), status);
        }
        let t = lang::text;
        let mut row = |what: &str, needs: i32, has: i32| {
            if needs > has {
                wrong.push(format!("{} {what}: {needs} of {has}", l.code()));
            }
        };
        let of = |s| button(t(s), 100);
        row("versions", button(t("Plain version: Secure Boot off"), 250) + 10 + button(t("Secure Boot version: Secure Boot on"), 0), 580);
        row("buttons", of("Make it") + 10 + of("Close"), 580 - 350);
        let update = button(&lang::fill(t("Update to {0}"), &[&"1.10.0"]), 0).max(button(&update::progress(100), 0));
        row("update", room(bold, t("1.  Your PC"), None).0 + 10 + update, 580);
        row("place", room(bold, t("2.  Where should it go?"), None).0 + 10 + of("Look again"), 580);
        let line = lang::fill(t("Setup {0}   -   Resizable BAR for NVIDIA, AMD and Arc cards, with nothing flashed"), &[&"1.10.0"]);
        row("title", room(plain, &line, None).0, 620 - 98 - 4);
        if !lang::checked(l) {
            row("unchecked", room(plain, &lang::unchecked(), None).0, 620 - 98 - 4);
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn the_slot_is_noted_as_the_start_program_reads_it() {
    use crate::sleep::{Card, NOTE, Sleeps, asks, lines, seen, tried, write};
    let card = |id: &str, bus, pci: &str, acpi: &str| Card { id: id.into(), bus, address: 0, paths: vec![pci.into(), acpi.into()] };
    let id = r"PCI\VEN_10DE&DEV_1E89&SUBSYS_00000000&REV_A1\4&1&0&0019";
    let mine = card(id, 6, "PCIROOT(0)#PCI(0301)#PCI(0000)", "ACPI(_SB_)#ACPI(PCI0)#ACPI(GPP8)#PCI(0000)");
    // The same words as in the start program's tests.
    assert_eq!(lines(std::slice::from_ref(&mine)), [r"\_SB_.PCI0.GPP8 03.1 06:00.0 10de:1e89"]);
    // Windows has the table of the last start already.
    let again = card(id, 6, "PCIROOT(0)#PCI(0301)#PCI(0000)", "ACPI(_SB_)#ACPI(PCI0)#ACPI(GPP8)#ACPI(SRBR)");
    assert_eq!(lines(std::slice::from_ref(&again)), lines(std::slice::from_ref(&mine)));
    // The board has a name for the card: most for Intel's processors.
    let theirs = card(id, 1, "PCIROOT(0)#PCI(0100)#PCI(0000)", "ACPI(_SB_)#ACPI(PCI0)#ACPI(PEG0)#ACPI(PEGP)");
    assert_eq!(lines(std::slice::from_ref(&theirs)), [r"\_SB_.PCI0.PEG0.PEGP 01.0 01:00.0 10de:1e89 card"]);
    // That is only for those who say yes, and only where it is of use.
    let both = lines(&[mine.clone(), theirs.clone()]);
    assert_eq!((both.len(), tried(&both)), (2, lines(std::slice::from_ref(&mine))));
    assert!(asks(&both, false) && !asks(&both, true) && !asks(&tried(&both), false));
    let of = |device: &str| vec![format!(r"\_SB_.PCI0.PEG0.PEGP 01.0 01:00.0 {device} card")];
    for device in ["10de:1e04", "10de:1f0a", "10de:1f82", "10de:2182"] {
        assert!(asks(&of(device), false), "{device}");
    }
    for device in ["10de:1c03", "10de:2503", "10de:2206", "1002:73df", "8086:1e04"] {
        assert!(!asks(&of(device), false), "{device}");
    }
    // Windows shows a device of our own; that something was added to the board's it does not, only the table.
    for (card, table, says) in [
        (&again, true, Some(Sleeps::Yes)),
        (&again, false, Some(Sleeps::Yes)),
        (&theirs, true, Some(Sleeps::Try)),
        (&theirs, false, None),
        (&mine, true, None),
    ] {
        assert_eq!(seen(std::slice::from_ref(card), table), says, "{card:?} {table}");
    }
    let deep = card(id, 0x2b, "PCIROOT(0)#PCI(0102)#PCI(0200)#PCI(1000)#PCI(0000)", "ACPI(_SB_)#ACPI(PCI0)#ACPI(GP17)#ACPI(UP00)#ACPI(DP10)#PCI(0000)");
    assert_eq!(lines(&[deep]), [r"\_SB_.PCI0.GP17.UP00.DP10 10.0 2b:00.0 10de:1e89"]);
    // ACPI does not go as far as its slot, or it is no slot, or a name is not to be understood.
    for (pci, acpi) in [
        ("PCIROOT(0)#PCI(0100)#PCI(0000)", "ACPI(_SB_)#ACPI(PCI0)#ACPI(PEG0)#ACPI(pegp)"),
        ("PCIROOT(0)#PCI(0100)#PCI(0000)", "ACPI(_SB_)#ACPI(PCI0)#ACPI(PEG0)#USB(0)"),
        ("PCIROOT(0)#PCI(0101)#PCI(0000)#PCI(0000)#PCI(0000)", "ACPI(_SB_)#ACPI(PCI0)#ACPI(GPP0)#PCI(0000)#PCI(0000)#PCI(0000)"),
        ("PCIROOT(0)#PCI(0200)", "ACPI(_SB_)#ACPI(PCI0)#ACPI(GFX0)"),
        ("PCIROOT(0)#PCI(0200)", "ACPI(_SB_)#ACPI(PCI0)#PCI(0200)"),
        ("PCIROOT(0)#PCI(0301)#PCI(0001)", "ACPI(_SB_)#ACPI(PCI0)#ACPI(GPP8)#PCI(0001)"),
        ("PCIROOT(0)#PCI(0301)#PCI(0000)", "ACPI(_SB_)#ACPI(PCI0)#ACPI(gpp8)#PCI(0000)"),
        ("", ""),
    ] {
        assert!(lines(&[card(id, 1, pci, acpi)]).is_empty(), "{acpi}");
    }
    let dir = std::env::temp_dir().join(format!("rebar-setup-sleep-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let root = format!("{}\\", dir.display());
    write(&root, &[]).unwrap();
    write(&root, &lines(&[mine])).unwrap();
    let text = std::fs::read_to_string(dir.join(NOTE)).unwrap();
    assert!(text.starts_with("\\_SB_.PCI0.GPP8 03.1 06:00.0 10de:1e89\r\n") && text.matches('\\').count() == 1);
    write(&root, &[]).unwrap();
    assert!(!dir.join(NOTE).exists());
    std::fs::remove_dir_all(dir).unwrap();
    // This PC: whatever it says, it can be asked.
    println!("NOTE {:?}", crate::sleep::here());
}

#[test]
fn after_a_restart_of_amds_driver_it_is_said_what_became_of_the_setting() {
    use amd::{After, State, after, restarted, values};
    let (root, card) = registry("driver-restart");
    assert!(values(root, &card).ends_with(": -, -, -, driver 31.0.21921.1000"), "{}", values(root, &card));
    amd::turn_on(root, &card).unwrap();
    assert!(values(root, &card).ends_with(": 1, 1, 1, driver 31.0.21921.1000"));
    assert_eq!(after(true, Some(again(root, &card).state), 2048), After::Stayed);
    // As AMD's driver does it: only the first of the three goes back to 0.
    let key = Key::open(root, &format!(r"SYSTEM\CurrentControlSet\Control\Class\{}", card.key), true).unwrap();
    key.set(amd::NAMES[0], &Value::number(0)).unwrap();
    assert_eq!(again(root, &card).state, State::Off);
    assert_eq!(after(true, Some(State::Off), 2048), After::Undone);
    assert!(restarted(After::Undone, &values(root, &card)).ends_with(": 0, 1, 1, driver 31.0.21921.1000"));
    // The window is gone, the driver did not start, or the card is not there any more.
    assert_eq!(after(true, Some(State::On), 256), After::Trouble);
    assert_eq!(after(false, Some(State::On), 2048), After::Trouble);
    assert_eq!(after(true, None, 2048), After::Trouble);
}

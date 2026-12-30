//! The card and its window, as Windows has set them up. The size is the one Windows gave the card's
//! memory window, not the one `nvidia-smi` shows: that can be the size the card merely offers.

use crate::radeon::{Radeon, is_arc, is_card};
use crate::report::SMALL;
use crate::switch::Level;
use crate::win::{LOCAL_MACHINE, narrow, registry_text, wide};
use crate::amd;
use std::ffi::c_void;
use std::ptr::null_mut;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Card {
    pub name: String,
    /// `10de:1e89`, or `1002:73bf` for one of AMD's, `8086:56a0` for one of Intel's.
    pub id: String,
    /// MB of memory on the card.
    pub memory: u64,
    /// MB of it the processor reaches at once: BAR1.
    pub window: u64,
    /// `610.47`
    pub driver: String,
    /// Only with one of AMD's or Intel's: how its window is turned on and off, for all games.
    pub amd: Option<Radeon>,
}

impl Card {
    /// All of the window, in bytes; while it is not open, the one the card will get.
    pub fn all(&self) -> u64 {
        (if self.window > SMALL { self.window } else { self.memory.next_power_of_two() }) << 20
    }

    /// What all games have now, with one of AMD's or Intel's cards: without the big window, there is nothing to use.
    pub fn level(&self) -> Option<Level> {
        if self.window > SMALL { self.amd?.level() } else { Some(Level::Off) }
    }
}

#[link(name = "cfgmgr32")]
unsafe extern "system" {
    fn CM_Get_Device_ID_List_SizeW(len: *mut u32, filter: *const u16, flags: u32) -> u32;
    fn CM_Get_Device_ID_ListW(filter: *const u16, list: *mut u16, len: u32, flags: u32) -> u32;
    fn CM_Locate_DevNodeW(dev: *mut u32, id: *const u16, flags: u32) -> u32;
    fn CM_Get_DevNode_Registry_PropertyW(dev: u32, what: u32, kind: *mut u32, data: *mut c_void, len: *mut u32, flags: u32) -> u32;
    fn CM_Get_First_Log_Conf(conf: *mut usize, dev: u32, flags: u32) -> u32;
    fn CM_Get_Next_Res_Des(next: *mut usize, at: usize, kind: u32, found: *mut u32, flags: u32) -> u32;
    fn CM_Get_Res_Des_Data_Size(len: *mut u32, at: usize, flags: u32) -> u32;
    fn CM_Get_Res_Des_Data(at: usize, data: *mut c_void, len: u32, flags: u32) -> u32;
    fn CM_Free_Res_Des_Handle(at: usize) -> u32;
    fn CM_Free_Log_Conf_Handle(conf: usize) -> u32;
}

#[link(name = "advapi32")]
unsafe extern "system" {
    fn RegGetValueW(key: isize, sub: *const u16, value: *const u16, flags: u32, kind: *mut u32, data: *mut c_void, len: *mut u32) -> i32;
}

/// The card that this is about. `nvidia`: what NVIDIA's interface calls its version (61047 for 610.47), if
/// NVIDIA's driver answers.
pub fn read(nvidia: Option<u32>) -> Option<Card> {
    let mut card = pick(cards(nvidia.unwrap_or(0)), nvidia.is_some())?;
    if let Some(device) = card.id.strip_prefix("1002:").and_then(|d| u16::from_str_radix(d, 16).ok()) {
        card.amd = Some(Radeon::read(LOCAL_MACHINE, device, &amd::cards()));
    } else if card.id.starts_with("8086:") {
        card.amd = Some(Radeon::ARC);
    }
    Some(card)
}

/// Of NVIDIA's cards the one with the most memory, and of the others; NVIDIA's goes first, unless only the
/// other has its window.
pub fn pick(cards: Vec<Card>, nvidia: bool) -> Option<Card> {
    let (n, a): (Vec<Card>, Vec<Card>) = cards.into_iter().partition(|c| c.id.starts_with("10de:"));
    let most = |c: Vec<Card>| c.into_iter().max_by_key(|c| c.memory);
    match (most(n).filter(|_| nvidia), most(a)) {
        (Some(n), Some(a)) if n.window <= SMALL && a.window > SMALL => Some(a),
        (n, a) => n.or(a),
    }
}

/// The maker and the number of a card this is about, from `PCI\VEN_10DE&DEV_1E89&...`: not the graphics
/// inside a processor.
pub fn known(id: &str) -> Option<(u16, u16)> {
    let id = id.to_uppercase();
    let (maker, rest) = id.strip_prefix("PCI\\VEN_")?.split_once("&DEV_")?;
    let (maker, device) = (u16::from_str_radix(maker, 16).ok()?, u16::from_str_radix(rest.get(..4)?, 16).ok()?);
    match maker {
        0x10de => true,
        0x1002 => is_card(device),
        0x8086 => is_arc(device),
        _ => false,
    }
    .then_some((maker, device))
}

/// The cards in this PC.
fn cards(nvidia: u32) -> Vec<Card> {
    let filter = wide("{4d36e968-e325-11ce-bfc1-08002be10318}");
    let mut list;
    unsafe {
        // The display cards that are there now.
        let mut len = 0;
        if CM_Get_Device_ID_List_SizeW(&mut len, filter.as_ptr(), 0x300) != 0 {
            return Vec::new();
        }
        list = vec![0u16; len as usize];
        if CM_Get_Device_ID_ListW(filter.as_ptr(), list.as_mut_ptr(), len, 0x300) != 0 {
            return Vec::new();
        }
    }
    list.split(|&c| c == 0)
        .map(String::from_utf16_lossy)
        .filter_map(|id| {
            let (maker, device) = known(&id)?;
            let mut dev = 0;
            if unsafe { CM_Locate_DevNodeW(&mut dev, wide(&id).as_ptr(), 0) } != 0 {
                return None;
            }
            let key = format!(r"SYSTEM\CurrentControlSet\Control\Class\{}", property(dev, 0xa));
            Some(Card {
                name: property(dev, 1),
                id: format!("{maker:04x}:{device:04x}"),
                memory: number(&key, "HardwareInformation.qwMemorySize") >> 20,
                window: windows(dev).into_iter().max().unwrap_or(0) >> 20,
                driver: match maker {
                    0x10de => format!("{}.{:02}", nvidia / 100, nvidia % 100),
                    // AMD's own number, `26.9.2`; Windows' where there is none, as with Intel's.
                    _ => ["RadeonSoftwareVersion", "DriverVersion"].iter().find_map(|v| registry_text(&key, v)).unwrap_or_default(),
                },
                amd: None,
            })
        })
        .collect()
}

fn property(dev: u32, what: u32) -> String {
    let mut b = [0u16; 300];
    let mut len = 600;
    unsafe { CM_Get_DevNode_Registry_PropertyW(dev, what, null_mut(), b.as_mut_ptr().cast(), &mut len, 0) };
    narrow(&b)
}

fn number(key: &str, value: &str) -> u64 {
    let (mut data, mut len) = (0u64, 8u32);
    let local_machine = 0x8000_0002u32 as i32 as isize;
    unsafe { RegGetValueW(local_machine, wide(key).as_ptr(), wide(value).as_ptr(), 0x48, null_mut(), (&raw mut data).cast(), &mut len) };
    data
}

/// The sizes of the card's memory windows in bytes: the ordinary ones and the large ones.
fn windows(dev: u32) -> Vec<u64> {
    let mut sizes = Vec::new();
    unsafe {
        let mut conf = 0;
        if CM_Get_First_Log_Conf(&mut conf, dev, 2) != 0 {
            return sizes;
        }
        for kind in [1, 7] {
            let mut at = conf;
            loop {
                let mut next = 0;
                let r = CM_Get_Next_Res_Des(&mut next, at, kind, null_mut(), 0);
                if at != conf {
                    CM_Free_Res_Des_Handle(at);
                }
                if r != 0 {
                    break;
                }
                let mut len = 0;
                CM_Get_Res_Des_Data_Size(&mut len, next, 0);
                let mut b = vec![0u8; len as usize];
                if CM_Get_Res_Des_Data(next, b.as_mut_ptr().cast(), len, 0) == 0 && b.len() >= 24 {
                    let n = |i: usize| u64::from_le_bytes(b[i..i + 8].try_into().unwrap());
                    sizes.push(n(16).saturating_sub(n(8)).saturating_add(1));
                }
                at = next;
            }
        }
        CM_Free_Log_Conf_Handle(conf);
    }
    sizes
}

/// The rest of the PC, for the results: what decides how much a game can gain.
pub fn pc() -> Vec<(&'static str, String)> {
    let text = |key: &str, value: &str| registry_text(key, value).map(|t| t.trim().to_string()).filter(|t| !t.is_empty());
    let bios = r"HARDWARE\DESCRIPTION\System\BIOS";
    let nt = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
    let build = text(nt, "CurrentBuildNumber").unwrap_or_default();
    let windows = if build.parse::<u32>().unwrap_or(0) >= 22000 { "11" } else { "10" };
    let board = [text(bios, "BaseBoardManufacturer"), text(bios, "BaseBoardProduct")].into_iter().flatten().collect::<Vec<_>>();
    vec![
        ("CPU", text(r"HARDWARE\DESCRIPTION\System\CentralProcessor\0", "ProcessorNameString").unwrap_or_default()),
        ("Board", board.join(" ")),
        ("Windows", format!("{windows} (build {build})")),
    ]
}


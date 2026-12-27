//! What AMD's driver says about Smart Access Memory. It only reads.
//!
//! `cargo run --example amd_driver -- 73df` asks the driver of this PC about the card with that device
//! number; with a file's full path behind it, that copy of AMD's interface.

use games::radeon;
use games::sys::LoadLibraryExW;
use games::win::wide;

fn main() {
    let mut args = std::env::args().skip(1);
    let device = args.next().and_then(|d| u16::from_str_radix(&d, 16).ok()).expect("a device number such as 73df");
    let (file, from) = args.next().map_or(("amdadlx64.dll".into(), 0x800), |f| (f, 0));
    let dll = unsafe { LoadLibraryExW(wide(&file).as_ptr(), std::ptr::null_mut(), from) };
    if dll.is_null() {
        return println!("{file} is not there: no AMD driver");
    }
    println!("Smart Access Memory of {device:04x}: {:?}", radeon::ask(dll, device));
}

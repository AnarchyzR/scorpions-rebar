//! Shows the box that will stand over a game: it counts down, hides for some seconds as it will while
//! measuring, and says that it is done. Nothing is measured, so it needs no administrator.
//!
//! `cargo run --release --example overlay`, click into a game or any other window, press Ctrl+Alt+B, and
//! again once the box is gone. `left` behind it (after `--`) takes the other corner, `fr` another language,
//! and the number of a window shows it once on that window's screen, without the key.

use games::lang::{self, Lang};
use games::overlay::{self, COUNT, Corner, LARGE, Overlay};
use games::sys::{Beep, GetForegroundWindow, RegisterHotKey};
use games::win::*;
use std::ptr::{null, null_mut};
use std::time::Instant;

const HIDDEN: u32 = 4;
const DONE: u32 = 5;

#[link(name = "user32")]
unsafe extern "system" {
    fn SetProcessDpiAwarenessContext(how: isize) -> BOOL;
}

/// As "Find the best" beeps.
fn sound(notes: &'static [(u32, u32)]) {
    std::thread::spawn(move || {
        for (hertz, ms) in notes {
            unsafe { Beep(*hertz, *ms) };
        }
    });
}

fn main() {
    let (mut corner, mut once) = (Corner::Right, None);
    for a in std::env::args().skip(1) {
        match (a.as_str(), Lang::of_code(&a), a.parse::<isize>()) {
            ("left", ..) => corner = Corner::Left,
            ("right", ..) => corner = Corner::Right,
            (_, Some(l), _) => lang::set(l),
            (_, _, Ok(window)) => once = Some(window),
            _ => return println!("Not known: {a}. It takes left or right, a language as fr, and a window's number."),
        }
    }
    unsafe {
        // As the program's manifest says it.
        SetProcessDpiAwarenessContext(-4);
        // It is in the program itself; here it comes from its file.
        let file = wide(concat!(env!("CARGO_MANIFEST_DIR"), "/../setup/scorpion.ico"));
        let logo = LoadImageW(null_mut(), file.as_ptr(), 1, LARGE, LARGE, 0x10);
        if once.is_none() {
            if RegisterHotKey(null_mut(), 1, 0x4003, b'B' as u32) == 0 {
                return println!("Another program uses Ctrl+Alt+B. Close it, then start this one again.");
            }
            println!("Click into the game, then press Ctrl+Alt+B. Close this window to end.");
            println!("A game that has the screen for itself hides it (DirectX 11 in exclusive full screen): then you only hear the beeps.");
        }
        let start = |game: HWND| {
            let o = Overlay::new(game, logo, corner).expect("no window");
            sound(&[(900, 200)]);
            o.say(&overlay::starting(COUNT));
            (o, Instant::now(), 0)
        };
        let mut shown = once.map(|n| start(n as HWND));
        SetTimer(null_mut(), 0, 50, null());
        let mut m: MSG = std::mem::zeroed();
        while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
            // The key; neither it nor the timer has a window.
            if m.hwnd.is_null() && m.message == 0x312 && shown.is_none() {
                shown = Some(start(GetForegroundWindow()));
            }
            if m.hwnd.is_null()
                && m.message == 0x113
                && let Some((o, since, seconds)) = &mut shown
                && since.elapsed().as_secs() as u32 > *seconds
            {
                *seconds += 1;
                match *seconds {
                    s if s < COUNT => o.say(&overlay::starting(COUNT - s)),
                    COUNT => o.hide(),
                    s if s == COUNT + HIDDEN => {
                        sound(&[(900, 150), (1300, 300)]);
                        o.say(overlay::done());
                    }
                    s if s == COUNT + HIDDEN + DONE => {
                        shown = None;
                        if once.is_some() {
                            return;
                        }
                    }
                    _ => (),
                }
            }
            DispatchMessageW(&m);
        }
    }
}

//! What people read: the question before the work, and what to do after it.

use crate::amd::State;
use crate::awake::Now;
use crate::boot::{self, Act, Boot, Hurdle};
use crate::lang::join;
use crate::package::{Package, fingerprint};
use crate::pc::Pc;
use crate::t;
use crate::targets::*;

/// The lines about this PC at the top of the window.
pub fn about(pc: &Pc) -> String {
    let mut all = vec![if pc.secure_boot {
        t!("Secure Boot is on, so the Secure Boot version fits.")
    } else {
        t!("Secure Boot is off, so the plain version fits.")
    }];
    if pc.old_way() {
        all.push(t!("Windows was installed the old way: its new-way start files are added for you."));
    }
    if pc.encrypted {
        all.push(t!("Windows' drive is encrypted (BitLocker or device encryption): have your recovery key ready before you restart."));
    }
    join(&all)
}

/// The room in the window for the texts that take more than one line: width and height. A test checks that
/// they fit in every language.
pub const ABOUT_ROOM: (i32, i32) = (580, 54);
pub const AMD_ROOM: (i32, i32) = (444, 40);
pub const HINT_ROOM: (i32, i32) = (580, 36);
pub const STATUS_ROOM: (i32, i32) = (350, 52);

/// The line below the list.
pub fn hint(nothing: bool) -> String {
    let hint = t!(
        "Plug in a USB stick and it shows up here by itself. Never offered: partitions with files on them, the one Windows runs from, and USB hard drives."
    );
    if nothing { join(&[t!("Nothing to put it on yet."), hint]) } else { hint.into() }
}

/// What stands beside "Make it" for the picked place.
pub fn status(picked: Option<&Action>) -> &'static str {
    match picked {
        None => t!("Pick a place above first."),
        Some(Action::Stick { .. }) => t!("The whole stick gets erased. You are asked once more before that."),
        Some(Action::Create { .. }) => t!("Not every BIOS can start from a partition. A USB stick is the surest way."),
        Some(Action::Update { .. }) => t!("Ready. Only the program's own files are replaced."),
        Some(_) => t!("Ready. Not every BIOS can start from a partition; a USB stick is the surest way."),
    }
}

/// The last question before anything is changed.
pub fn question(t: &Target) -> (String, bool) {
    match &t.action {
        Action::Stick { .. } => (
            t!(
                "ERASE this USB stick?\n\n{0}\n{1}\n\nEverything on it will be gone and cannot be brought back. Only click Yes if it is the right stick and you need nothing on it.",
                t.title,
                t.detail.strip_prefix(t!("The whole stick is ERASED.")).unwrap_or(&t.detail).trim_start()
            ),
            true,
        ),
        Action::Format { letter } => (
            t!(
                "Format this partition?\n\n{0}\n\nIt is empty now. After this, {1}: is for Scorpion's Rebar. No other partition is changed.",
                t.title,
                letter
            ),
            true,
        ),
        Action::Create { shrink: Some(l) } => (
            t!(
                "Make a new partition?\n\n{0}\n\n{1}: keeps all its files and gets {2} smaller. As before any change to a drive: have a copy of the files you cannot lose, and do not switch the PC off while it works.",
                t.title,
                l,
                size(NEW)
            ),
            true,
        ),
        Action::Create { shrink: None } => {
            (t!("Make a new partition?\n\n{0}\n\nIt uses free space that no partition has. Your other partitions stay as they are.", t.title), false)
        }
        Action::Fill { .. } => (t!("Put Scorpion's Rebar here?\n\n{0}\n\nNothing is erased.", t.title), false),
        Action::Update { .. } => {
            (t!("Replace Scorpion's Rebar here?\n\n{0}\n\nOnly its own files are replaced. Nothing else is changed.", t.title), false)
        }
    }
}

/// A stick or partition with an older version on it.
pub fn older(letter: char, there: &str, here: &str) -> String {
    t!(
        "{0}: still has version {1} of Scorpion's Rebar. This setup has {2}.\n\nPut the newer files on it now? That is the start program (the UEFI files) and the Games program. Only Scorpion's Rebar's own files are replaced. Nothing else is changed.",
        letter,
        there,
        here
    )
}

/// The line about an AMD card that needs a setting in Windows, and what the button beside it says.
pub fn amd(names: &str, state: State) -> (String, &'static str) {
    match state {
        State::Off => (t!("{0}: AMD's Windows driver leaves the big window unused until a setting is changed.", names), t!("Turn it on")),
        State::On => (t!("{0}: AMD's setting for the big window is on. A new driver can undo it: then look here again.", names), t!("Turn it off")),
        State::NoDriver => (t!("{0}: AMD's driver is not installed. Install it first, then start this setup again.", names), t!("Turn it on")),
    }
}

/// The same about a laptop's NVIDIA card, which is better kept awake.
pub fn awake(names: &str, now: Now) -> (String, &'static str) {
    let line = match now {
        Now::Off => return (t!("{0}: on a laptop, the big window can end in a blue screen when Windows switches the card off.", names), t!("Keep it awake")),
        Now::Waits => t!("{0} stays awake from the next restart on. Open this setup again then: it checks that.", names),
        Now::Awake => t!("{0} stays awake. A new driver can undo it: then look here again.", names),
        Now::Asleep { windows: true } => t!("{0} sleeps in spite of the setting. Install NVIDIA's HD Audio driver, then look here again.", names),
        Now::Asleep { windows: false } => t!("{0} sleeps in spite of the setting. With the big window, a blue screen is possible: please tell us on GitHub.", names),
    };
    (line, t!("Let it sleep"))
}

/// The line about starting with the big window by itself, and what the button beside it says.
pub fn boot(b: &Boot) -> (String, &'static str) {
    let act = b.act();
    let line = match (b.now, b.hurdle) {
        (boot::Now::Waits, _) => t!("The try is set: restart the PC, then open this setup again. It says whether it worked.").into(),
        (boot::Now::Missed, None) => t!("This Windows was not started by the try, or not with the big window. Try it again, without the boot menu?").into(),
        (boot::Now::Missed, h) if !matches!(h, Some(Hurdle::Fast | Hurdle::Sleep(_))) => t!("This Windows was not started by the try, or not with the big window. Take it out, then you can try again.").into(),
        (boot::Now::Elsewhere, _) => t!("The PC's boot list has an entry for a stick or partition that is not there now.").into(),
        (boot::Now::First { .. }, Some(Hurdle::Card)) => t!("The PC starts with the big window by itself, but the graphics card does not surely stay awake now: see the line above, or take this out.").into(),
        (boot::Now::First { .. }, _) if b.fast => t!("The PC starts with the big window by itself, but Windows' Fast Startup is on again: turn it off, or take this out.").into(),
        (boot::Now::First { .. }, Some(Hurdle::Sleep(_))) => t!("The PC starts with the big window by itself, but this laptop goes to sleep again. Turn that off, or take this out.").into(),
        (boot::Now::First { through: true }, _) => t!("The PC starts with the big window by itself. Hold N while it starts for Windows as always.").into(),
        (boot::Now::First { through: false }, _) => t!("It is first in the PC's boot list, but this Windows was started another way, or without the stick.").into(),
        (_, Some(Hurdle::Fast)) => t!("Start with it every time? Windows' Fast Startup has to be off for that.").into(),
        (_, Some(Hurdle::Sleep(_))) => t!("Start with it every time? This laptop must not go to sleep by itself for that, or when you close it.").into(),
        (_, Some(Hurdle::Card)) => t!("Start with it every time? First the graphics card has to stay awake: see the line above. Then look here again.").into(),
        (_, Some(Hurdle::Window)) => t!("Start with it every time? First start once with the big window, from the boot menu. Then look here again.").into(),
        (_, Some(Hurdle::Several)) => {
            let letters: Vec<String> = b.several.iter().map(|o| format!("{}:", o.letter)).collect();
            t!("Start with it every time? Scorpion's Rebar is there more than once ({0}). Pick one of them below.", letters.join(", "))
        }
        (_, Some(Hurdle::Files(l))) => t!("Start with it every time? {0}: needs the files of this setup first: pick it below.", l),
        (_, Some(Hurdle::Secure(l))) => t!("Start with it every time? {0}: needs the Secure Boot version first: pick it below.", l),
        (_, Some(Hurdle::Partition(l))) => t!("Start with it every time? {0}: cannot do that. It works with a stick that this setup made.", l),
        (_, Some(Hurdle::List)) => t!("Start with it every time? This PC's boot list cannot be changed from here, only in the BIOS setup.").into(),
        (boot::Now::Out, None) if !b.several.is_empty() => {
            t!("Start with the big window every time from {0}:, without the boot menu? It begins with one try.", b.place.as_ref().map_or('?', |p| p.letter))
        }
        (boot::Now::Out, None) => t!("Start with the big window every time, without the boot menu? It begins with one try.").into(),
        (boot::Now::Worked, None) => t!("The try worked. Should the PC start with the big window every time?").into(),
        (boot::Now::Behind, None) => t!("Something else was put first in the PC's boot list, so the big window no longer comes by itself.").into(),
    };
    let button = match act {
        Act::Not | Act::Try => t!("Try it"),
        Act::Again => t!("Try again"),
        Act::EveryTime => t!("Every time"),
        Act::FirstAgain => t!("Put it first"),
        Act::TakeOut => t!("Take it out"),
        Act::HowFast | Act::HowSleep(_) => t!("How?"),
    };
    (line, button)
}

/// What to do now, for this PC, this version and this place. `amd`: there is an AMD card that needs a
/// setting in Windows, and how that is; `awake`: there is a laptop's NVIDIA card, and whether it is kept
/// awake.
pub fn next(pc: &Pc, package: Package, stick: bool, letter: char, amd: Option<State>, awake: Option<Now>, held: bool) -> String {
    let mut steps: Vec<String> = Vec::new();
    if pc.encrypted {
        steps.push(
            t!("Windows' drive is encrypted. Have your BitLocker recovery key ready first (account.microsoft.com/devices/recoverykey): Windows may ask for it.")
                .into(),
        );
    }
    let mut bios = vec![t!("In the BIOS setup, turn Above 4G Decoding ON.")];
    if pc.laptop {
        bios.push(t!("No such setting, as on many laptops? Then press R on the first start: that report says whether the big window is possible, and changes nothing."));
    } else {
        bios.push(t!("No such setting? Go on without it: the program then tries another way, and tells you first."));
    }
    bios.push(match package {
        Package::Plain if pc.secure_boot => t!("Turn Secure Boot OFF: this version needs that."),
        Package::Plain => t!("Secure Boot stays off."),
        Package::Secure if pc.secure_boot => t!("Secure Boot stays on."),
        Package::Secure if pc.old_way() => {
            t!("Turn CSM OFF and Secure Boot ON. With CSM off, Windows starts only through this, until you turn Secure Boot off and CSM on again.")
        }
        Package::Secure => t!("Turn Secure Boot ON."),
    });
    if pc.old_way() && package == Package::Plain {
        bios.push(t!("Leave CSM as it is."));
    }
    steps.push(join(&bios));

    let mut start = Vec::new();
    if stick {
        start.push(t!("Leave the stick in.").to_string());
    }
    start.push(match pc.menu_key() {
        Some(k) => t!("Restart and press {0} again and again while the PC starts.", k),
        None => t!("Restart and press your board's boot menu key while the PC starts (often F12, F11, F8 or F9).").into(),
    });
    start.push(
        if stick {
            t!("In the menu, pick the stick's \"UEFI:\" line.")
        } else {
            t!("In the menu, pick the \"UEFI:\" line with this drive's name.")
        }
        .into(),
    );
    steps.push(join(&start));
    if !stick {
        steps.push(t!("No such line? Not every BIOS lists a partition there. Then use a USB stick instead: start this setup again.").into());
    }
    if package == Package::Secure {
        // The key's fingerprint is no text for a language's file.
        let [a, b] = fingerprint();
        steps.push(format!(
            "{}\r\n        {a}\r\n        {b}\r\n    {}",
            t!(
                "The first time only, in the blue screens: at \"Security Violation\" press Enter. At \"Press any key\" press a key within 10 seconds. Pick \"Enroll key from disk\", then the drive, then scorpions-rebar.cer. Under \"View key 0\" the fingerprint must be"
            ),
            t!("If it is not, pick \"Continue\", then \"No\". If it is: Enter, \"Continue\", \"Yes\", \"Reboot\". Then open the boot menu again.")
        ));
    }
    steps.push(t!("Press Enter for Windows with the big window, N for Windows as always, or R for a report that changes nothing.").into());

    let games = || {
        join(&[
            if stick {
                t!("Then, in Windows, open Scorpions-Rebar-Games.exe on the stick.").into()
            } else {
                t!("Then, in Windows, open Scorpions-Rebar-Games.exe on {0}:.", letter)
            },
            t!("With an NVIDIA card: NVIDIA's driver uses the big window only for the games on its own list. There you turn it on for all your games with one click, and \"Find the best\" measures a game and leaves it at the best setting: faster, or as fast and smoother.").into(),
            t!("With an AMD card: it says whether AMD's driver uses the big window, and measures what a game gains.").into(),
            t!("With an Intel Arc card: there is nothing to switch, Intel's driver uses the big window by itself. It measures what a game gains.").into(),
        ])
    };
    steps.push(match amd {
        None => games(),
        Some(State::On) => join(&[
            t!("AMD's setting in Windows is on for your card: there is nothing more to do."),
            t!("Is the window open? GPU-Z shows its size, on the Advanced page under Resizable BAR: that size is what counts."),
            t!("After you install a new AMD driver, start this setup again and see if the setting is still on."),
        ]),
        Some(State::Off) if held => t!("AMD's setting stays off: this driver is newer than 25.3.1, and on this card that setting can stop it.").into(),
        Some(State::Off) => t!("AMD's setting in Windows is still off, so AMD's driver leaves the big window unused. Start this setup again and click \"Turn it on\".").into(),
        Some(State::NoDriver) => {
            t!("Install AMD's driver, start this setup again and click \"Turn it on\", then restart as in the steps above: AMD's driver leaves the big window unused without that setting.").into()
        }
    });

    match awake {
        Some(Now::Awake) => {}
        // An AMD card, or one whose sound part the laptop hides.
        None if pc.laptop => steps.push(t!("With the big window, Windows can crash with a blue screen when it switches this laptop's graphics card off to save power, and this setup cannot keep this card awake. It is better to press N for now. If you try the big window, save your work often.").into()),
        None => {}
        Some(Now::Off) => {
            steps.push(t!("Windows can crash with a blue screen when it switches this laptop's graphics card off to save power. Start this setup again and click \"Keep it awake\".").into())
        }
        Some(Now::Waits) => steps.push(t!("On this laptop, press N the first time, and open this setup again in Windows: it checks whether the graphics card really stays awake. If it does, press Enter from the next start on.").into()),
        Some(Now::Asleep { windows: true }) => {
            steps.push(t!("This laptop's graphics card sleeps in spite of the setting, so Windows can crash with a blue screen with the big window. NVIDIA's own sound driver may help: start NVIDIA's installer, choose \"Custom\" and tick \"HD Audio Driver\". Then open this setup again and click \"Keep it awake\". Press N until then.").into())
        }
        Some(Now::Asleep { windows: false }) => {
            steps.push(t!("This laptop's graphics card sleeps in spite of the setting, so Windows can crash with a blue screen with the big window. Press N for now, and tell us on GitHub.").into())
        }
    }
    if pc.laptop {
        steps.push(t!("Do not let the laptop sleep while the big window is on, and leave the lid open.").into());
    }
    // On a laptop only where the card stays awake.
    if !pc.laptop || matches!(awake, Some(Now::Waits | Now::Awake)) {
        steps.push(t!("Has it worked a few times? Then you can do without the boot menu: while Windows runs with the big window, open this setup again and click \"Try it\". After one try, the PC can start like that by itself every time.").into());
    }
    steps.push(t!("To switch the PC off, hold Shift while you click Shut down. Without Shift, Windows keeps a part of itself for the next start, and we have not tried that with the big window yet.").into());

    let mut text = format!("{}\r\n\r\n", t!("Take a photo of this page with your phone: you cannot see it while the PC restarts."));
    for (i, s) in steps.iter().enumerate() {
        text += &format!("{}.  {s}\r\n\r\n", i + 1);
    }
    let mut end = vec![t!("The window stays until you restart.").to_string()];
    if !(pc.old_way() && package == Package::Secure) {
        end.push(
            if stick {
                t!("Restart without the stick and the PC is as before.")
            } else {
                t!("Restart without the boot menu and the PC is as before.")
            }
            .into(),
        );
    }
    if amd == Some(State::On) {
        end.push(t!("AMD's setting stays on until you click \"Turn it off\" in this setup.").into());
    }
    if matches!(awake, Some(Now::Waits | Now::Awake)) {
        end.push(t!("The graphics card stays awake until you click \"Let it sleep\" in this setup.").into());
    }
    end.push(t!("These steps are also on {0}: in READ ME FIRST.txt.", letter));
    text + &join(&end)
}

//! The texts: what stands beside a game, and the results people can send.

use crate::amd::State as Setting;
use crate::card::Card;
use crate::lang::join;
use crate::radeon::{Radeon, Sam, Way};
use crate::sleep::Sleeps;
use crate::store::{Run, Store};
use crate::switch::{LEVELS, Level, State, file};
use crate::t;
use std::fmt::Write as _;

pub const ISSUES: &str = "github.com/Wallsy19/scorpions-rebar/issues";

/// A card without the big window has 256 MB.
pub const SMALL: u64 = 256;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Average {
    pub fps: f64,
    pub low: f64,
    pub runs: usize,
}

/// One for each of `LEVELS`, where it was measured.
pub type Each = [Option<Average>; 4];

/// Less than this, in percent, is nothing: two runs of one scene differ by as much on their own.
pub const NOTHING: f64 = 3.0;

/// The measurements that belong together, with the window as it was then: each "Find the best" by
/// itself, since the next one may be at another spot, and all single ones. The newest is last.
fn together(runs: &[Run], file: &str, window: u64) -> Vec<Each> {
    let of: Vec<&Run> = runs.iter().filter(|r| r.file.eq_ignore_ascii_case(file) && r.window == window).collect();
    let mut series: Vec<&str> = Vec::new();
    for r in &of {
        series.retain(|s| *s != r.series);
        series.push(&r.series);
    }
    let average = |s: &str, level: Level| {
        let these: Vec<&&Run> = of.iter().filter(|r| r.series == s && r.level == level).collect();
        let n = these.len() as f64;
        (!these.is_empty()).then(|| Average {
            fps: these.iter().map(|r| r.fps).sum::<f64>() / n,
            low: these.iter().map(|r| r.low).sum::<f64>() / n,
            runs: these.len(),
        })
    };
    series.into_iter().map(|s| LEVELS.map(|l| average(s, l))).collect()
}

fn count(m: &Each) -> usize {
    m.iter().flatten().count()
}

/// What counts for a game: the newest measurements that compare anything.
pub fn measured(runs: &[Run], file: &str, window: u64) -> Each {
    let all = together(runs, file, window);
    all.iter().rev().find(|m| count(m) > 1).or(all.last()).copied().unwrap_or_default()
}

/// How much faster the second is, in percent.
pub fn gain(a: Average, b: Average) -> f64 {
    (b.fps / a.fps - 1.0) * 100.0
}

/// Whether the game was measured to be slower with it on.
pub fn slower(runs: &[Run], file: &str, window: u64) -> bool {
    let m = measured(runs, file, window);
    matches!((m[0], m[1]), (Some(off), Some(on)) if gain(off, on) <= -NOTHING)
}

/// More than this, in percent, in the slowest 1% is clearly smoother. A single hitch moves that
/// number far more than it moves the average.
pub const SMOOTHER: f64 = 10.0;

fn low_gain(a: Average, b: Average) -> f64 {
    (b.low / a.low - 1.0) * 100.0
}

/// Whether `b` is clearly better than `a`: faster, and its slowest frames no slower; or as fast,
/// and clearly smoother.
pub fn beats(a: Average, b: Average) -> bool {
    let (fps, low) = (gain(a, b), low_gain(a, b));
    (fps >= NOTHING && low >= -5.0) || (fps > -NOTHING && low >= SMOOTHER)
}

/// What stays when each one has to beat the best so far, from Off up: `now` unless another is clearly
/// better; of two that are as good, the smaller change.
pub fn best(m: &Each, now: Level) -> Level {
    let Some(mut is) = m[now as usize] else { return now };
    let mut best = now;
    for l in LEVELS {
        if let Some(a) = m[l as usize].filter(|a| beats(is, *a)) {
            (best, is) = (l, a);
        }
    }
    best
}

/// The numbers, and what follows from them.
pub fn verdict(m: &Each, now: Level) -> String {
    let each: Vec<String> =
        LEVELS.into_iter().filter_map(|l| m[l as usize].map(|a| format!("{} {:.0}", l.said(), a.fps))).collect();
    let numbers = t!("{0} fps.", each.join(", "));
    if count(m) < 2 {
        return join(&[numbers.as_str(), t!("\"Find the best\" measures the others too.")]);
    }
    // Where it stands now was perhaps not measured.
    let now = if m[now as usize].is_some() { now } else { LEVELS.into_iter().find(|l| m[*l as usize].is_some()).unwrap() };
    let best = best(m, now);
    let is = m[best as usize].unwrap();
    if m.iter().flatten().all(|a| gain(is, *a).abs() < NOTHING && low_gain(is, *a).abs() < SMOOTHER) {
        return join(&[numbers.as_str(), t!("About the same.")]);
    }
    let mut over = Vec::new();
    if let Some(off) = m[0].filter(|_| best != Level::Off) {
        if gain(off, is) >= NOTHING {
            over.push(format!("{:+.0}%", gain(off, is)));
        }
        if low_gain(off, is) >= SMOOTHER {
            over.push(t!("1% lows {0}", format!("{:+.0}%", low_gain(off, is))));
        }
    }
    let over: String = over.iter().map(|o| format!(", {o}")).collect();
    join(&[numbers, t!("Best: {0}.", format!("{}{over}", best.said()))])
}

/// The second line of a game in the list.
pub fn detail(state: &State, runs: &[Run], path: &str, window: u64) -> String {
    let m = measured(runs, file(path), window);
    if count(&m) > 0 {
        return verdict(&m, state.level);
    }
    match (state.nvidia, state.level != Level::Off) {
        (Some(true), true) => t!("NVIDIA has it on for this game."),
        (Some(true), false) => t!("Off, although NVIDIA has it on for this game."),
        (Some(false), true) => t!("NVIDIA keeps it off for this game: it may run worse."),
        (Some(false), false) => t!("NVIDIA keeps it off for this game."),
        (None, true) => t!("On. Not measured yet."),
        (None, false) => t!("Off. NVIDIA has no setting for this game."),
    }
    .into()
}

/// With an Arc card, it is the window itself that is there or not: the runs are compared across both.
fn as_one(runs: &[Run], window: u64) -> Vec<Run> {
    runs.iter().map(|r| Run { window, ..r.clone() }).collect()
}

/// The same with an AMD or Arc card, where all games have what `now` says.
pub fn detail_amd(way: Way, now: Option<Level>, runs: &[Run], path: &str, window: u64) -> String {
    let all = if way == Way::Itself { as_one(runs, window) } else { runs.to_vec() };
    let m = measured(&all, file(path), window);
    match count(&m) {
        0 => t!("Not measured yet.").into(),
        1 if way == Way::Itself => {
            let (l, a) = LEVELS.into_iter().find_map(|l| m[l as usize].map(|a| (l, a))).unwrap();
            let other = if l == Level::Off {
                t!("Start the PC with the big window and measure it again.")
            } else {
                t!("Start the PC without the big window and measure it again.")
            };
            join(&[&t!("{0} fps.", format!("{} {:.0}", l.said(), a.fps)), other])
        }
        1 if way != Way::Software => {
            let (l, a) = LEVELS.into_iter().find_map(|l| m[l as usize].map(|a| (l, a))).unwrap();
            let other = if l == Level::Off {
                t!("Turn AMD's setting on, restart the PC and measure it again.")
            } else {
                t!("Turn AMD's setting off, restart the PC and measure it again.")
            };
            join(&[&t!("{0} fps.", format!("{} {:.0}", l.said(), a.fps)), other])
        }
        _ => verdict(&m, now.unwrap_or_default()),
    }
}

/// What a game was measured with, in a sentence.
pub fn set_to(way: Option<Way>, level: Level) -> String {
    match way {
        None => t!("set to {0}", level.said()),
        Some(Way::Software) => t!("with Smart Access Memory {0}", level.said()),
        Some(Way::Setting(_)) => t!("with AMD's setting {0}", level.said()),
        Some(Way::Itself) => t!("with the big window {0}", level.said()),
    }
}

/// The button above the games with an AMD or Arc card, and whether it can do anything.
pub fn button_amd(way: Way) -> (&'static str, bool) {
    match way {
        Way::Software => (t!("Open AMD Software"), true),
        Way::Setting(Setting::On) => (t!("Turn it off for all games"), true),
        Way::Setting(Setting::Off) => (t!("Turn it on for all games"), true),
        Way::Setting(Setting::NoDriver) | Way::Itself => (t!("Turn it on for all games"), false),
    }
}

/// The room in the window for the texts that take more than one line: width and height. A test checks that
/// they fit in every language.
pub const ABOUT_ROOM: (i32, i32) = (740, 38);
pub const HINT_ROOM: (i32, i32) = (740, 36);
pub const STATUS_ROOM: (i32, i32) = (740, 70);

/// The line below the games with an NVIDIA card.
pub fn hint() -> &'static str {
    t!(
        "On: as NVIDIA does it, with about 1 GB of the big window. 1.5 GB and Full: with more of it. It counts from the game's next start. Some games gain, some get slower. Undo everything puts NVIDIA's settings back."
    )
}

/// How to measure with an NVIDIA card.
pub fn measuring() -> &'static str {
    t!(
        "Pick a game above and click Find the best. It measures the game with each setting, one after the other, tells you each step, and leaves it at the best: faster, or as fast and smoother. Then send us the results: they show which games gain."
    )
}

/// The line below the games with an AMD or Arc card.
pub fn hint_amd(way: Way) -> &'static str {
    match way {
        Way::Software => {
            t!(
                "AMD's driver has one switch for all games, Smart Access Memory, and only AMD Software can turn it: under Performance, Tuning. The screen can go black for a moment. Some games gain, some get slower."
            )
        }
        Way::Setting(_) => {
            t!(
                "AMD's setting counts for all games, from the next restart of the PC. Some games gain, some get slower. A new AMD driver can undo it: then look here again."
            )
        }
        Way::Itself => t!("There is nothing to switch with an Intel Arc card: once the big window is open, Intel's driver uses it by itself."),
    }
}

/// How to measure with an AMD or Arc card.
pub fn measuring_amd(way: Way) -> &'static str {
    match way {
        Way::Software => {
            t!(
                "Pick a game above and click Find the best. It measures the game with Smart Access Memory on and off, tells you each step, and says which is better. Then send us the results: they show which games gain."
            )
        }
        Way::Setting(_) => {
            t!(
                "Stand still at a busy spot in a game and press Ctrl+Alt+B: it beeps, measures for a minute, and beeps twice. Then turn AMD's setting on or off above, restart the PC, and measure again at the same spot: the list says which is better. Then send us the results: they show which games gain."
            )
        }
        Way::Itself => {
            t!(
                "Stand still at a busy spot in a game and press Ctrl+Alt+B: it beeps, measures for a minute, and beeps twice. Then start the PC without the big window (N on the stick), and measure again at the same spot: the list says which is better. Then send us the results: they show which games gain."
            )
        }
    }
}

/// Why it is not certain what the games have now.
pub fn unknown_amd(r: &Radeon) -> &'static str {
    match r.sam {
        _ if r.waits => t!("AMD's setting was changed. Restart the PC first: until then the driver does as before."),
        Some(Sam::No) => t!("AMD's driver says that this PC cannot have Smart Access Memory, so there is nothing to compare. Please send us the results."),
        _ => t!("AMD's driver does not say whether Smart Access Memory is on. A newer AMD driver may."),
    }
}

fn about_amd(r: &Radeon) -> &'static str {
    match (r.level(), r.way) {
        (None, _) => unknown_amd(r),
        (Some(Level::Off), Way::Software) => t!("Smart Access Memory is OFF: no game uses it."),
        (Some(_), Way::Software) => t!("Smart Access Memory is on: AMD's driver uses it for your games."),
        (_, Way::Itself) => t!("Intel's driver uses it by itself."),
        (_, Way::Setting(Setting::On)) => t!("AMD's setting is on: its driver can use it for your games."),
        (_, Way::Setting(Setting::Off)) => t!("AMD's setting is OFF: its driver leaves it unused."),
        (_, Way::Setting(Setting::NoDriver)) => t!("AMD's driver is not installed."),
    }
}

pub fn size(mb: u64) -> String {
    if mb >= 1024 && mb.is_multiple_of(1024) { format!("{} GB", mb / 1024) } else { format!("{mb} MB") }
}

/// In what the start program says of a start without the big window (src/report.rs there).
pub const NONE: &str = "no big window: ";

/// The first lines of the window.
/// `fast`: Windows' Fast Startup is on. After *Shut down*, Windows wakes up as it was then, with the small window.
/// `last`: what came of the last start through Scorpion's Rebar, as its report says it.
/// `sleeps`: whether the PC can sleep with the big window open, where that is known. AMD's and Intel's cards
/// have no table for it, and no room left here; for laptops the start program's own screen says it.
pub fn about(card: Option<&Card>, fast: bool, last: Option<&str>, sleeps: Option<Sleeps>) -> String {
    let Some(c) = card else {
        return t!("No NVIDIA, AMD or Intel Arc card was found, or its driver does not answer. Nothing can be switched here.").into();
    };
    if c.window > SMALL {
        let open = t!("{0}: the big window is open, {1} (256 MB without it).", c.name, size(c.window));
        let sleep = match sleeps.filter(|_| c.amd.is_none()) {
            Some(Sleeps::Yes) => t!("The PC can sleep: the card is set up again when it wakes."),
            Some(Sleeps::Try) => t!("Sleep should work, but nobody has tried it with a board like this: save everything first."),
            Some(Sleeps::No) => t!("Do not let the PC sleep now: the screen can stay black after it."),
            None => "",
        };
        join(&[open.as_str(), sleep, c.amd.map_or("", |r| about_amd(&r))])
    } else {
        let closed = t!("{0}: the big window is NOT open, it is {1}.", c.name, size(c.window));
        let said = last.map(|l| t!("The last start through Scorpion's Rebar: {0}.", l));
        let rest = match &said {
            Some(l) => l,
            None if c.amd.is_some() => t!("Start the PC through Scorpion's Rebar first: until then no game can use it."),
            None => t!("Start the PC through Scorpion's Rebar first: until then the switches do nothing."),
        };
        // Where it did not open, the report says why, and it is not this.
        let woken = if fast && last.is_none_or(|l| !l.contains(NONE)) { t!("Done that already? Windows' Fast Startup is on: then click Restart, not Shut down.") } else { "" };
        join(&[closed.as_str(), rest, woken])
    }
}

/// What people can send. In English, whatever the window speaks: it is read here, and compared. Only games that were measured are named; no folders, no names of people.
pub fn log(version: &str, card: Option<&Card>, pc: &[(&str, String)], store: &Store, switched: &[(String, String, State)]) -> String {
    let mut t = format!("SCORPION'S REBAR GAMES {version}: RESULTS\n\n");
    match card {
        Some(c) => {
            writeln!(t, "Card:    {} ({}), {} of memory", c.name, c.id, size(c.memory)).unwrap();
            let open = if c.window > SMALL { "open" } else { "NOT open" };
            writeln!(t, "Window:  {}, {open}", size(c.window)).unwrap();
            writeln!(t, "Driver:  {}", c.driver).unwrap();
            if let Some(r) = c.amd.filter(|r| r.way != Way::Itself) {
                let sam = match r.sam {
                    Some(Sam::On) => "on",
                    Some(Sam::Off) => "off",
                    Some(Sam::No) => "not possible, says the driver",
                    None => "the driver does not say",
                };
                let setting = match r.way {
                    Way::Software | Way::Itself => "",
                    Way::Setting(Setting::On) => "; the setting is on",
                    Way::Setting(Setting::Off) => "; the setting is off",
                    Way::Setting(Setting::NoDriver) => "; no driver",
                };
                writeln!(t, "AMD:     Smart Access Memory: {sam}{setting}{}", if r.waits { ", from the next restart" } else { "" }).unwrap();
            }
        }
        None => t.push_str("Card:    no NVIDIA, AMD or Intel Arc card found\n"),
    }
    for (what, text) in pc {
        writeln!(t, "{:<9}{text}", format!("{what}:")).unwrap();
    }

    let was_measured = |exe: &str| store.runs.iter().any(|r| r.file.eq_ignore_ascii_case(exe));
    let mut games: Vec<(&str, &str)> = Vec::new();
    for (name, path, _) in switched.iter().filter(|s| was_measured(file(&s.1))) {
        games.push((name, file(path)));
    }
    let rest = switched.len() - games.len();
    for r in &store.runs {
        if !games.iter().any(|g| g.1.eq_ignore_ascii_case(&r.file)) {
            games.push((&r.game, &r.file));
        }
    }
    if games.is_empty() {
        t.push_str("\nNo game has been measured yet.\n");
    }
    for (name, exe) in games {
        writeln!(t, "\n{name} ({exe})").unwrap();
        let nvidia = card.is_none_or(|c| c.amd.is_none());
        if let Some((_, _, s)) = switched.iter().find(|s| nvidia && file(&s.1).eq_ignore_ascii_case(exe)) {
            let nvidia = match s.nvidia {
                Some(true) => "on",
                Some(false) => "off",
                None => "no setting",
            };
            writeln!(t, "  Now {}. NVIDIA's own choice: {nvidia}.", s.level.name().to_lowercase()).unwrap();
        }
        let runs: Vec<&Run> = store.runs.iter().filter(|r| r.file.eq_ignore_ascii_case(exe)).collect();
        for r in &runs {
            let level = r.level.name().to_uppercase();
            writeln!(
                t,
                "  {}  {level:<6}  {:6.1} fps   slowest 1%: {:6.1} fps   {:.0} s, window {}",
                r.when,
                r.fps,
                r.low,
                r.seconds,
                size(r.window)
            )
            .unwrap();
        }
        let mut windows: Vec<u64> = runs.iter().map(|r| r.window).collect();
        windows.sort();
        windows.dedup();
        let mut all = store.runs.clone();
        if card.is_some_and(|c| c.amd == Some(Radeon::ARC)) {
            // Off is the small window there: one comparison, under the size of the big one.
            windows.drain(..windows.len() - 1);
            all = as_one(&all, windows[0]);
        }
        for w in windows {
            for m in together(&all, exe, w) {
                let Some((from, a)) = LEVELS.into_iter().find_map(|l| m[l as usize].map(|a| (l, a))) else { continue };
                for l in LEVELS.into_iter().filter(|l| *l > from) {
                    let Some(b) = m[l as usize] else { continue };
                    writeln!(
                        t,
                        "  {} against {} with the {} window: {:+.1}% fps, {:+.1}% in the slowest 1% ({} and {} runs)",
                        l.name(),
                        from.name(),
                        size(w),
                        gain(a, b),
                        (b.low / a.low - 1.0) * 100.0,
                        b.runs,
                        a.runs
                    )
                    .unwrap();
                }
            }
        }
    }
    if rest > 0 {
        writeln!(t, "\nSwitched, but not measured: {rest}").unwrap();
    }
    write!(
        t,
        "\nThis is everything in it: no names, no folders, no other programs.\nSend it here, in a new issue: {ISSUES}\n"
    )
    .unwrap();
    t
}

/// After an update: what it did not touch.
pub fn updated(version: &str) -> String {
    t!(
        "This is version {0} now.\n\nYour stick is as before and goes on working. For the newest files on it too, open the setup: it updates itself, then the stick.",
        version
    )
}

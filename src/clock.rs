//! The PC's clock, to the minute: a start that the PC makes by itself so soon after the last one is
//! most likely there because the last one hung.

use crate::uefi::{RuntimeServices, Time};
use core::fmt;
use core::ptr::null_mut;

/// In the report, before the time at which a start with the big window began.
pub const STARTED: &str = "big window, by the PC's clock: ";
/// Behind that time, if this start came soon after another one and nobody pressed a key.
pub const AGAIN: &str = ", soon after the one before";
/// The time of this start before what came of it, where the BIOS tells one.
pub struct When(pub Option<Clock>);

impl core::fmt::Display for When {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        self.0.map_or(Ok(()), |c| write!(f, "{c}, "))
    }
}

/// What Scorpion's Rebar Setup writes below the report when Windows runs with the big window: that start
/// did not hang, so the next one may come as soon as it likes.
pub const WELL: &str = "Windows came up with the big window";
/// Minutes between two starts that make the second one careful. The screen says to wait 5 minutes
/// for Windows before switching the PC off.
const SOON: u32 = 10;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Clock {
    pub year: u16,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
}

impl fmt::Display for Clock {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04}-{:02}-{:02} {:02}:{:02}", self.year, self.month, self.day, self.hour, self.minute)
    }
}

impl Clock {
    /// What the firmware's clock says, if it says something that can be a time.
    ///
    /// # Safety
    /// `rt` is the firmware's.
    pub unsafe fn now(rt: &RuntimeServices) -> Option<Clock> {
        let mut t = Time::default();
        // SAFETY: as the caller says; the time is written into `t`.
        let status = unsafe { (rt.get_time)(&mut t, null_mut()) };
        let c = Clock { year: t.year, month: t.month, day: t.day, hour: t.hour, minute: t.minute };
        (status == 0).then_some(c).filter(Clock::fits)
    }

    fn fits(&self) -> bool {
        (1998..=9999).contains(&self.year) && (1..=12).contains(&self.month) && (1..=31).contains(&self.day) && self.hour < 24 && self.minute < 60
    }

    /// The time behind [`STARTED`] in a report, and whether [`AGAIN`] follows it. None where the setup
    /// has written [`WELL`].
    pub fn in_report(text: &[u8]) -> Option<(Clock, bool)> {
        let find = |what: &str| text.windows(what.len()).position(|w| w == what.as_bytes());
        let at = find(STARTED)? + STARTED.len();
        if find(WELL).is_some() {
            return None;
        }
        let t = text.get(at..at + 16)?;
        let again = text[at + 16..].starts_with(AGAIN.as_bytes());
        let n = |from: usize, to: usize| t[from..to].iter().try_fold(0u16, |n, c| c.is_ascii_digit().then(|| n * 10 + u16::from(c - b'0')));
        let two = |from| n(from, from + 2).map(|n| n as u8);
        let marks = (t[4], t[7], t[10], t[13]) == (b'-', b'-', b' ', b':');
        Some(Clock { year: n(0, 4)?, month: two(5)?, day: two(8)?, hour: two(11)?, minute: two(14)? }).filter(|c| marks && c.fits()).map(|c| (c, again))
    }

    /// Whole minutes, from some day long ago on.
    fn minutes(&self) -> u32 {
        // The year from March on, so that a leap day comes last in it.
        let (y, m) = (u32::from(self.year), u32::from(self.month));
        let (y, m) = if m > 2 { (y, m - 3) } else { (y - 1, m + 9) };
        let days = 365 * y + y / 4 - y / 100 + y / 400 + (153 * m + 2) / 5 + u32::from(self.day);
        // A u32 holds the minutes of 8000 years.
        (days * 24 + u32::from(self.hour)) * 60 + u32::from(self.minute)
    }

    /// Whether this is so soon after `last` that the start then may have hung. Before it as well: a
    /// clock without a battery begins anew each time.
    pub fn soon_after(&self, last: Clock) -> bool {
        self.minutes().abs_diff(last.minutes()) < SOON
    }
}

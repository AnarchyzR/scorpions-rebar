//! A little text with the logo in a top corner of the screen, over the game: how long until it is measured, and
//! when that is done. It is a window of its own, so nothing goes into the game. It never takes the
//! keyboard, and clicks go through it to what is below.
//!
//! It shows over games in a window and in borderless full screen, which many games simply call full screen.
//! One that has the screen for itself, as DirectX 11 in exclusive full screen, hides it: only the beeps are
//! left there.

use crate::sys::*;
use crate::win::*;
use crate::{lang, t};
use std::ptr::{null, null_mut};

/// The seconds it counts down before measuring.
pub const COUNT: u32 = 5;

// Its measures, on a screen at 100%: from the screen's edge, around everything, between logo and text.
const GAP: i32 = 18;
const EDGE: i32 = 8;
const BETWEEN: i32 = 12;
const LOGO: i32 = 56;
const LETTERS: i32 = 22;
/// The program's logo is loaded in this size, and made smaller here.
pub const LARGE: i32 = 256;

pub fn starting(seconds: u32) -> String {
    t!("Starting in {0}", seconds)
}

pub fn done() -> &'static str {
    t!("Done, you can close the game")
}

/// Where it stands: at the top, on this side.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Corner {
    #[default]
    Right,
    Left,
}

/// Red, green, blue, and how much it covers what is below; the colours are multiplied with that already.
pub(crate) type Pixel = [f32; 4];

/// Belongs to the thread that made it, which has to fetch its messages. Gone when dropped.
pub struct Overlay {
    window: HWND,
    game: HWND,
    corner: Corner,
    logo: Vec<Pixel>,
}

impl Overlay {
    /// Hidden at first. It goes to the screen where the game's window is. `logo` is an icon of the size `LARGE`.
    pub fn new(game: HWND, logo: HANDLE, corner: Corner) -> Option<Overlay> {
        unsafe {
            let c = Canvas::new(LARGE, LARGE)?;
            DrawIconEx(c.dc, 0, 0, logo, LARGE, LARGE, 0, null_mut(), 3);
            let logo = cut_out(c.pixels(), LARGE as usize);
            let instance = GetModuleHandleW(null());
            let class = wide("ScorpionsRebarOverlay");
            // From the second time on it is there already, which is fine.
            RegisterClassExW(&WNDCLASSEXW {
                size: size_of::<WNDCLASSEXW>() as u32,
                style: 0,
                proc_: Some(DefWindowProcW),
                cls_extra: 0,
                wnd_extra: 0,
                instance,
                icon: null_mut(),
                cursor: null_mut(),
                background: null_mut(),
                menu: null(),
                class: class.as_ptr(),
                icon_small: null_mut(),
            });
            // Always on top, not in the taskbar, never active; layered and transparent: clicks go through.
            let ex = 0x8 | 0x80 | 0x0800_0000 | 0x8_0000 | 0x20;
            let window = CreateWindowExW(ex, class.as_ptr(), null(), 0x8000_0000, 0, 0, 0, 0, null_mut(), null_mut(), instance, null());
            (!window.is_null()).then_some(Overlay { window, game, corner, logo })
        }
    }

    /// Shows this text. The game may have changed the screen's size meanwhile, so it finds its place anew.
    pub fn say(&self, text: &str) {
        unsafe {
            let mut screen = MonitorFromWindow(self.game, 2);
            if screen.is_null() {
                // The game was closed: the box stays on the screen where it is.
                screen = MonitorFromWindow(self.window, 2);
            }
            let mut info = MONITORINFO { size: size_of::<MONITORINFO>() as u32, ..MONITORINFO::default() };
            GetMonitorInfoW(screen, &mut info);
            let (mut dpi, mut same) = (96, 96);
            GetDpiForMonitor(screen, 0, &mut dpi, &mut same);
            let n = |n: i32| n * dpi as i32 / 96;
            // Grey edges, not coloured ones: what is below is not known.
            let f = CreateFontW(-n(LETTERS), 0, 0, 0, 600, 0, 0, 0, 1, 0, 0, 4, 0, wide(lang::now().font()).as_ptr());
            let left = n(EDGE + LOGO + BETWEEN);
            let (w, h) = (left + room(f as isize, text, None).0 + n(EDGE + BETWEEN), n(LOGO + 2 * EDGE));
            let Some(c) = Canvas::new(w, h) else {
                DeleteObject(f);
                return;
            };
            let before = SelectObject(c.dc, f);
            SetBkMode(c.dc, 1);
            SetTextColor(c.dc, 0xff_ff_ff);
            // In the middle of the height, on one line, "&" as it is.
            DrawTextW(c.dc, wide(text).as_ptr(), -1, &mut RECT { left, top: 0, right: w, bottom: h }, 0x4 | 0x20 | 0x800);
            SelectObject(c.dc, before);
            DeleteObject(f);
            let letters = c.pixels().iter().map(|p| (p & 0xff) as f32 / 255.0).collect();
            let logo = smaller(&self.logo, LARGE as usize, n(LOGO) as usize);
            c.put(&together(letters, &logo, w as usize, n(LOGO) as usize, n(EDGE) as usize));
            // Nobody sees this title, but programs that read the screen aloud find it.
            SetWindowTextW(self.window, wide(text).as_ptr());
            let (at, size) = (place(info.whole, w, n(GAP), self.corner), [w, h]);
            // As opaque as each pixel says. Without the new picture the old text would come back.
            if UpdateLayeredWindow(self.window, null_mut(), &at, &size, c.dc, &[0, 0], 0, &0x01ff_0000, 2) == 0 {
                return self.hide();
            }
            // On top of all others, shown, not active; place and size stay.
            SetWindowPos(self.window, -1isize as HWND, 0, 0, 0, 0, 0x10 | 0x40 | 0x1 | 0x2);
        }
    }

    pub fn hide(&self) {
        unsafe { ShowWindow(self.window, 0) };
    }
}

impl Drop for Overlay {
    fn drop(&mut self) {
        unsafe { DestroyWindow(self.window) };
    }
}

/// The box's top left point on this screen.
pub(crate) fn place(screen: RECT, w: i32, gap: i32, corner: Corner) -> [i32; 2] {
    let x = match corner {
        Corner::Right => screen.right - gap - w,
        Corner::Left => screen.left + gap,
    };
    [x, screen.top + gap]
}

/// A picture in memory that Windows can draw into, black at first.
pub(crate) struct Canvas {
    dc: HANDLE,
    bitmap: HANDLE,
    before: HANDLE,
    bits: *mut u32,
    len: usize,
}

impl Canvas {
    pub(crate) fn new(w: i32, h: i32) -> Option<Canvas> {
        unsafe {
            // 32 bits for each pixel, the top line first.
            let head = BITMAPINFOHEADER { size: 40, w, h: -h, planes: 1, bits: 32, ..BITMAPINFOHEADER::default() };
            let mut bits = null_mut();
            let bitmap = CreateDIBSection(null_mut(), &head, 0, &mut bits, null_mut(), 0);
            if bitmap.is_null() {
                return None;
            }
            let dc = CreateCompatibleDC(null_mut());
            Some(Canvas { dc, bitmap, before: SelectObject(dc, bitmap), bits: bits.cast(), len: (w * h) as usize })
        }
    }

    pub(crate) fn pixels(&self) -> &[u32] {
        unsafe {
            // Windows may still be drawing.
            GdiFlush();
            std::slice::from_raw_parts(self.bits, self.len)
        }
    }

    pub(crate) fn put(&self, pixels: &[Pixel]) {
        let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u32;
        for (i, [r, g, b, a]) in pixels.iter().take(self.len).enumerate() {
            unsafe { *self.bits.add(i) = byte(*a) << 24 | byte(*r) << 16 | byte(*g) << 8 | byte(*b) };
        }
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.before);
            DeleteDC(self.dc);
            DeleteObject(self.bitmap);
        }
    }
}

/// The logo without the black ground around its shield: in each line, what is dark up to its red edge.
pub(crate) fn cut_out(pixels: &[u32], size: usize) -> Vec<Pixel> {
    let part = |p: u32, by: u32| (p >> by & 0xff) as f32 / 255.0;
    let mut out: Vec<Pixel> = pixels.iter().map(|&p| [part(p, 16), part(p, 8), part(p, 0), 1.0]).collect();
    let dark = |p: &&mut Pixel| p[..3].iter().all(|&c| c < 0.2);
    for line in out.chunks_exact_mut(size) {
        line.iter_mut().take_while(dark).for_each(|p| *p = [0.0; 4]);
        line.iter_mut().rev().take_while(dark).for_each(|p| *p = [0.0; 4]);
    }
    out
}

/// Each new pixel is the mean of those it stands for.
pub(crate) fn smaller(from: &[Pixel], size: usize, to: usize) -> Vec<Pixel> {
    let part = |i: usize| i * size / to..((i + 1) * size).div_ceil(to);
    let mean = |x: usize, y: usize| {
        let all = part(y).flat_map(|y| part(x).map(move |x| from[y * size + x]));
        let (sum, n) = all.fold(([0.0; 4], 0.0), |(s, n), p: Pixel| (std::array::from_fn(|i| s[i] + p[i]), n + 1.0));
        sum.map(|s| s / n)
    };
    (0..to * to).map(|i| mean(i % to, i / to)).collect()
}

/// Logo and letters, with a soft shadow below both, so that they can be read on a bright picture too.
pub(crate) fn together(letters: Vec<f32>, logo: &[Pixel], w: usize, size: usize, edge: usize) -> Vec<Pixel> {
    let h = letters.len() / w;
    let over = |top: Pixel, below: Pixel| -> Pixel { std::array::from_fn(|i| top[i] + below[i] * (1.0 - top[3])) };
    let mut out: Vec<Pixel> = letters.into_iter().map(|a| [a; 4]).collect();
    for (i, p) in logo.iter().enumerate() {
        out[(i / size + edge) * w + i % size + edge] = *p;
    }
    let mut shadow: Vec<f32> = out.iter().map(|p| p[3]).collect();
    let reach = (edge / 3).max(1);
    for _ in 0..2 {
        shadow = (0..w * h)
            .map(|i| {
                let (x, y) = (i % w, i / w);
                let near = |at: usize, end: usize| at.saturating_sub(reach)..(at + reach + 1).min(end);
                let sum: f32 = near(y, h).flat_map(|y| near(x, w).map(move |x| y * w + x)).map(|i| shadow[i]).sum();
                sum / ((2 * reach + 1) * (2 * reach + 1)) as f32
            })
            .collect();
    }
    for (p, s) in out.iter_mut().zip(shadow) {
        *p = over(*p, [0.0, 0.0, 0.0, (s * 1.8).min(0.75)]);
    }
    out
}

//! What people read, in their language. The English text in the program is the key; the other languages
//! are in `languages\*.txt`, where everybody can correct them without knowing any code. The results that
//! people send stay English, so that they can be read here.

use std::collections::HashMap;
use std::fmt::Display;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    English,
    Chinese,
    Spanish,
    Portuguese,
    Russian,
    Turkish,
    French,
    Japanese,
    Hungarian,
}

pub const LANGS: [Lang; 9] = [
    Lang::English, Lang::Chinese, Lang::Spanish, Lang::Portuguese, Lang::Russian, Lang::Turkish, Lang::French, Lang::Japanese,
    Lang::Hungarian,
];

const FILES: [&str; 9] = [
    "",
    include_str!("../../languages/zh-CN.txt"),
    include_str!("../../languages/es.txt"),
    include_str!("../../languages/pt-BR.txt"),
    include_str!("../../languages/ru.txt"),
    include_str!("../../languages/tr.txt"),
    include_str!("../../languages/fr.txt"),
    include_str!("../../languages/ja.txt"),
    include_str!("../../languages/hu.txt"),
];

type Texts = HashMap<String, String>;

impl Lang {
    /// Its own name for itself, in the list to choose from.
    pub fn name(self) -> &'static str {
        ["English", "简体中文", "Español", "Português (Brasil)", "Русский", "Türkçe", "Français", "日本語", "Magyar"][self as usize]
    }

    /// The name of its file, and what its lines there start with.
    pub fn code(self) -> &'static str {
        ["en", "zh-CN", "es", "pt-BR", "ru", "tr", "fr", "ja", "hu"][self as usize]
    }

    /// The font that has its letters.
    pub fn font(self) -> &'static str {
        match self {
            Lang::Chinese => "Microsoft YaHei UI",
            Lang::Japanese => "Yu Gothic UI",
            _ => "Segoe UI",
        }
    }

    /// The one for Windows' number of a language. Traditional Chinese is another script: English.
    pub fn of_windows(id: u16) -> Lang {
        match (id & 0x3ff, id) {
            (_, 0x0804 | 0x1004) => Lang::Chinese,
            (0x0a, _) => Lang::Spanish,
            (0x16, _) => Lang::Portuguese,
            (0x19, _) => Lang::Russian,
            (0x1f, _) => Lang::Turkish,
            (0x0c, _) => Lang::French,
            (0x11, _) => Lang::Japanese,
            (0x0e, _) => Lang::Hungarian,
            _ => Lang::English,
        }
    }

    pub fn of_code(code: &str) -> Option<Lang> {
        LANGS.into_iter().find(|l| l.code() == code.trim())
    }

    /// Its texts, by the English ones.
    pub fn texts(self) -> &'static Texts {
        static ALL: [OnceLock<Texts>; 9] = [const { OnceLock::new() }; 9];
        ALL[self as usize].get_or_init(|| parse(FILES[self as usize], self.code()).into_iter().collect())
    }

    pub fn file(self) -> &'static str {
        FILES[self as usize]
    }
}

/// The pairs in a language's file: a line `en: ...`, and below it one with the language's own code. `\n`
/// is a new line. Everything else is a remark.
pub fn parse(file: &str, code: &str) -> Vec<(String, String)> {
    let mut pairs = Vec::new();
    let mut english = None;
    for line in file.lines() {
        let after = |code: &str| line.strip_prefix(code)?.strip_prefix(": ").map(|t| t.trim_end().replace("\\n", "\n"));
        if let Some(t) = after("en") {
            english = Some(t);
        } else if let Some(t) = after(code)
            && let Some(en) = english.take()
        {
            pairs.push((en, t));
        }
    }
    pairs
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetUserDefaultUILanguage() -> u16;
}

/// The language in which Windows itself speaks to this person.
pub fn windows() -> Lang {
    Lang::of_windows(unsafe { GetUserDefaultUILanguage() })
}

static NOW: AtomicUsize = AtomicUsize::new(0);

// Tests run side by side: each has a language of its own.
#[cfg(test)]
thread_local!(static HERE: std::cell::Cell<Lang> = const { std::cell::Cell::new(Lang::English) });

pub fn now() -> Lang {
    #[cfg(test)]
    return HERE.get();
    #[cfg(not(test))]
    LANGS[NOW.load(Ordering::Relaxed)]
}

pub fn set(l: Lang) {
    #[cfg(test)]
    HERE.set(l);
    NOW.store(l as usize, Ordering::Relaxed);
}

/// The text in the language of now; in English where that has none.
pub fn text(english: &'static str) -> &'static str {
    now().texts().get(english).map_or(english, String::as_str)
}

/// One more line for the texts that take several, where the words are longer than in English.
pub fn more() -> i32 {
    if now() == Lang::English { 0 } else { 17 }
}

/// Whether somebody who speaks this language has read all its texts: AnarchyzR did for French, drd4-q for
/// Russian.
pub fn checked(l: Lang) -> bool {
    matches!(l, Lang::English | Lang::French | Lang::Russian)
}

/// The line for the other languages: nobody who speaks them has read the texts yet.
pub fn unchecked() -> String {
    crate::t!("Not checked by a native speaker yet. Help us: {0}", "github.com/Wallsy19/scorpions-rebar")
}

/// Sentences, one after the other. Chinese and Japanese have no space between them.
pub fn join<S: AsRef<str>>(sentences: &[S]) -> String {
    let all: Vec<&str> = sentences.iter().map(AsRef::as_ref).filter(|s| !s.is_empty()).collect();
    all.join(if matches!(now(), Lang::Chinese | Lang::Japanese) { "" } else { " " })
}

/// Puts the arguments where `{0}`, `{1}` and so on are.
pub fn fill(text: &str, with: &[&dyn Display]) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find('{') {
        out += &rest[..at];
        rest = &rest[at..];
        let end = rest.find('}').unwrap_or(0);
        match rest.get(1..end).and_then(|n| n.parse::<usize>().ok()).and_then(|n| with.get(n)) {
            Some(value) => {
                out += &value.to_string();
                rest = &rest[end + 1..];
            }
            None => {
                out.push('{');
                rest = &rest[1..];
            }
        }
    }
    out + rest
}

/// A text for people: `t!("Close")`, or `t!("{0} is empty.", name)`. A test looks for all of them, and
/// for a translation of each.
#[macro_export]
macro_rules! t {
    ($english:literal) => { $crate::lang::text($english) };
    ($english:literal, $($with:expr),+ $(,)?) => {
        $crate::lang::fill($crate::lang::text($english), &[$(&$with as &dyn std::fmt::Display),+])
    };
}

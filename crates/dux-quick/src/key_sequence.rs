//! `QKeySequence`: up to four key presses, as text and as the numbers of events.

use dux_engine::{Engine, Value};
use dux_scene::{KeyEvent, Modifiers};

use crate::host;
use crate::key_names::{ALIASES, MAC_NAMES, NAMES, STANDARD, STANDARD_ON_LINUX};
use crate::keys::{KEY_BACKTAB, KEY_TAB};

const SHIFT: u32 = Modifiers::SHIFT.0;
const CTRL: u32 = Modifiers::CONTROL.0;
const ALT: u32 = Modifiers::ALT.0;
const META: u32 = Modifiers::META.0;
const NUM: u32 = Modifiers::KEYPAD.0;
pub const MODIFIERS: u32 = SHIFT | CTRL | ALT | META | NUM;

/// In the order they are written.
const PORTABLE: [(u32, &str); 5] = [(META, "Meta+"), (CTRL, "Ctrl+"), (ALT, "Alt+"), (SHIFT, "Shift+"), (NUM, "Num+")];
/// What the menus of macOS show.
const MAC: [(u32, &str); 5] = [(META, "⌃"), (ALT, "⌥"), (SHIFT, "⇧"), (CTRL, "⌘"), (NUM, "Num")];

/// Each key with its modifiers in one number, as `Qt.CTRL | Qt.Key_A`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Sequence(pub Vec<u32>);

impl Sequence {
    /// Text that isn't all understood gives an empty sequence.
    pub fn parse(text: &str) -> Self {
        let mut keys = Vec::new();
        let mut rest = text;
        while !rest.is_empty() && keys.len() < 4 {
            // A comma right after a plus, or at the start, is the key.
            let from = rest.char_indices().nth(1).map_or(rest.len(), |(i, _)| i);
            let mut end = rest[from..].find(',').map_or(rest.len(), |i| i + from);
            if rest[..end].ends_with('+') && rest[end..].starts_with(',') && !rest[..end].ends_with("++") {
                end += 1;
            }
            let Some(key) = key(&rest[..end]) else { return Self::default() };
            keys.push(key);
            rest = rest[end..].strip_prefix(',').unwrap_or("");
            rest = if rest.trim().is_empty() { "" } else { rest.trim_start() };
        }
        Self(keys)
    }

    /// The bindings of a `StandardKey`. Those of macOS are its windows', not those of Qt's offscreen platform there.
    pub fn standard(number: usize, e: &Engine) -> Vec<Self> {
        let Some((windows, mac)) = STANDARD.get(number) else { return Vec::new() };
        let linux = || STANDARD_ON_LINUX.iter().find(|(n, _)| *n == number).map_or(*windows, |(_, keys)| *keys);
        let all = match host::platform(e).map(|p| p.plugin_name()) {
            Some("cocoa") => mac,
            Some("wayland" | "xcb") => linux(),
            _ => windows,
        };
        all.split("; ").filter(|t| !t.is_empty()).map(Self::parse).collect()
    }

    /// All that a value of `sequence` or `sequences` stands for.
    pub fn of(v: &Value, e: &Engine) -> Vec<Self> {
        let all = match v {
            Value::Number(n) => Self::standard(*n as usize, e),
            v => v.as_str().map(|s| vec![Self::parse(s)]).unwrap_or_default(),
        };
        all.into_iter().filter(|s| !s.0.is_empty()).collect()
    }

    pub fn portable(&self) -> String {
        self.text(&PORTABLE, &[])
    }

    pub fn native(&self) -> String {
        if cfg!(target_os = "macos") { self.text(&MAC, MAC_NAMES) } else { self.portable() }
    }

    fn text(&self, modifiers: &[(u32, &str)], names: &[(u32, &str)]) -> String {
        let one = |k: &u32| {
            let held: String = modifiers.iter().filter(|(m, _)| k & m != 0).map(|(_, t)| *t).collect();
            let key = k & !MODIFIERS;
            let named = names.iter().chain(NAMES).find(|(n, _)| *n == key).map(|(_, t)| (*t).to_owned());
            held + &named.or_else(|| char::from_u32(key).map(String::from)).unwrap_or_default()
        };
        self.0.iter().map(one).collect::<Vec<_>>().join(", ")
    }
}

fn key(text: &str) -> Option<u32> {
    let mut modifiers = 0;
    let mut rest = text;
    if rest.trim().is_empty() {
        return (rest == " ").then_some(32);
    }
    rest = rest.trim_start();
    while let Some(at) = rest.char_indices().skip(1).find(|(_, c)| *c == '+').map(|(i, _)| i) {
        let name = rest[..at].trim();
        modifiers |= PORTABLE.iter().find(|(_, t)| t[..t.len() - 1].eq_ignore_ascii_case(name))?.0;
        rest = &rest[at + 1..];
        if rest == " " {
            return Some(modifiers | 32);
        }
        rest = rest.trim_start();
    }
    let name = rest.trim_end();
    let mut chars = name.chars();
    if let (Some(c), None) = (chars.next(), chars.next()) {
        let mut upper = c.to_uppercase();
        let single = upper.next().filter(|_| upper.next().is_none());
        return Some(modifiers | single.unwrap_or(c) as u32);
    }
    let known = NAMES.iter().find(|(_, t)| t.eq_ignore_ascii_case(name)).map(|(k, _)| *k);
    let known = known.or_else(|| ALIASES.iter().find(|(t, _)| t.eq_ignore_ascii_case(name)).map(|(_, k)| *k));
    Some(modifiers | known?)
}

/// The keys an event may be meant as, the most exact first: Ctrl++ is typed with Shift on many keyboards.
pub fn meanings(e: &KeyEvent) -> Vec<u32> {
    let modifiers = e.modifiers.0 & MODIFIERS;
    let mut all = vec![e.key | modifiers];
    let letter = char::from_u32(e.key).is_some_and(char::is_alphabetic);
    if modifiers & SHIFT != 0 && (33..0x0100_0000).contains(&e.key) && !letter {
        all.push(e.key | modifiers & !SHIFT);
        if e.plain != 0 && e.plain != e.key {
            all.push(e.plain | modifiers);
        }
    }
    if e.key == KEY_BACKTAB {
        all.push(KEY_TAB | modifiers | SHIFT);
        all.push(KEY_BACKTAB | modifiers & !SHIFT);
    }
    if modifiers & NUM != 0 {
        let without: Vec<u32> = all.iter().map(|k| k & !NUM).collect();
        all.extend(without);
    }
    all
}

/// Whether an event is one of the bindings of a `StandardKey`.
pub fn is_standard(e: &KeyEvent, number: usize, engine: &Engine) -> bool {
    let key = e.key | e.modifiers.0 & MODIFIERS & !NUM;
    Sequence::standard(number, engine).iter().any(|s| s.0 == [key])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sign_is_also_its_key_with_shift() {
        let (key, plain) = (u32::from('!'), u32::from('1'));
        let modifiers = dux_scene::Modifiers(CTRL | SHIFT);
        let text = "!".into();
        let e = KeyEvent { pressed: true, key, text, modifiers, repeat: false, scan_code: 0, plain, time_ms: 0 };
        for keys in ["Ctrl+Shift+!", "Ctrl+!", "Ctrl+Shift+1"] {
            assert!(meanings(&e).contains(&Sequence::parse(keys).0[0]), "{keys}");
        }
        assert!(!meanings(&e).contains(&(CTRL | plain)));
    }

    #[test]
    fn reads_as_qt_does() {
        for (text, keys) in [
            ("Num++", &[NUM | 43][..]),
            ("Ctrl + A", &[CTRL | 65]),
            ("é", &[0xc9]),
            ("ß", &[0xdf]),
            ("aa", &[]),
            ("Ctrl", &[]),
            ("Ctrl+", &[]),
            ("+", &[43]),
            ("Ctrl+,,A", &[CTRL | 44, 65]),
            ("A, ", &[65]),
            ("A,B,C,D,E", &[65, 66, 67, 68]),
            ("Ctrl+K Ctrl+C", &[]),
            ("Launch (A)", &[0x0100_00ac]),
            ("Ctrl+Escape", &[CTRL | 0x0100_0000]),
            ("Ctrl+ ", &[CTRL | 32]),
            (" ", &[32]),
        ] {
            assert_eq!(Sequence::parse(text).0, keys, "{text}");
        }
    }
}

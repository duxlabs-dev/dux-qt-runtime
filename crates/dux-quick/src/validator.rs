//! `IntValidator`, `DoubleValidator` and `RegularExpressionValidator`: what a `TextInput` lets through.

use std::cell::RefCell;
use std::rc::Rc;

use dux_engine::{Native, Obj, SigId, Slot, Value, class, locale};
use regex_automata::hybrid::dfa::{Cache, DFA};
use regex_automata::util::syntax;
use regex_automata::{Input, MatchKind};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum State {
    /// Typing on can't make it right.
    Invalid,
    Intermediate,
    Acceptable,
}

class! {
    pub VALIDATOR "Validator": dux_engine::builtin::QT_OBJECT, mod base {
        kind: Kind::Abstract("Validator is an abstract class");
        signals { CHANGED "changed"; }
        enums { "State" { Invalid = 0, Intermediate = 1, Acceptable = 2 } }
    }
}

class! {
    pub INT_VALIDATOR "IntValidator": VALIDATOR, mod int {
        state: |_| Rc::new(Bounds);
        props {
            BOTTOM "bottom": Ty::Int => Def::Num(-2_147_483_648.0);
            TOP "top": Ty::Int => Def::Num(2_147_483_647.0);
            LOCALE "locale": Ty::String, flag::RESET;
        }
        notify {
            "localeNameChanged" => "locale";
        }
    }
}

class! {
    pub DOUBLE_VALIDATOR "DoubleValidator": VALIDATOR, mod double {
        state: |_| Rc::new(Bounds);
        props {
            BOTTOM "bottom": Ty::Real => Def::Num(f64::NEG_INFINITY);
            TOP "top": Ty::Real => Def::Num(f64::INFINITY);
            DECIMALS "decimals": Ty::Int => Def::Num(-1.0);
            NOTATION "notation": Ty::Enum("Notation") => Def::Num(1.0);
            LOCALE "locale": Ty::String, flag::RESET;
        }
        notify {
            "localeNameChanged" => "locale";
        }
        enums { "Notation" { StandardNotation = 0, ScientificNotation = 1 } }
    }
}

class! {
    pub REGEXP_VALIDATOR "RegularExpressionValidator": VALIDATOR, mod regexp {
        state: |_| Rc::new(Expression::default());
        props { EXPRESSION "regularExpression": Ty::Var; }
    }
}

struct Bounds;

impl Native for Bounds {
    fn begin(&self, o: &Obj) {
        let slot = if o.is_class(&INT_VALIDATOR) { int::LOCALE } else { double::LOCALE };
        o.set_quiet(slot, &*locale::system());
    }

    fn reset(&self, o: &Obj, slot: Slot) -> bool {
        o.set(slot, &*locale::system());
        true
    }

    fn changed(&self, o: &Obj, _: Slot, _: &Value) {
        tell(o);
    }
}

/// Once the new value is in place.
fn tell(o: &Obj) {
    o.emit(base::CHANGED, &[]);
}

pub const CHANGED: SigId = base::CHANGED;

/// The signs a locale writes numbers with: the decimal point and what parts thousands.
fn signs(o: &Obj, slot: Slot) -> [char; 2] {
    let made = locale::make(o, &[o.get(slot)]).ok();
    let sign = |name, or| match made.clone() {
        Some(Value::Js(r)) => o.engine().js().get(&r, name).text().chars().next().unwrap_or(or),
        _ => or,
    };
    [sign("decimalPoint", '.'), sign("groupSeparator", ',')]
}

pub fn validate(o: &Obj, text: &str) -> State {
    if o.is_class(&INT_VALIDATOR) {
        let bounds = [o.num(int::BOTTOM), o.num(int::TOP)];
        whole(text, bounds, signs(o, int::LOCALE)[1])
    } else if o.is_class(&DOUBLE_VALIDATOR) {
        let bounds = [o.num(double::BOTTOM), o.num(double::TOP)];
        let decimals = usize::try_from(o.num(double::DECIMALS) as i64).ok();
        real(text, bounds, decimals, o.num(double::NOTATION) == 1.0, signs(o, double::LOCALE))
    } else if let Some(e) = o.state::<Expression>() {
        e.validate(text)
    } else {
        State::Acceptable
    }
}

/// Digits without what parts thousands, and whether it stands where it should.
fn digits(s: &str, group: char) -> Option<(String, bool)> {
    if s.starts_with(group)
        || s.contains(&format!("{group}{group}"))
        || !s.chars().all(|c| c.is_ascii_digit() || c == group)
    {
        return None;
    }
    let mut parts = s.split(group);
    let first = parts.next().unwrap_or_default().len();
    let (mut grouped, mut sound) = (false, true);
    for p in parts {
        grouped = true;
        sound &= p.len() == 3;
    }
    Some((s.replace(group, ""), !grouped || sound && first <= 3))
}

/// The sign and the rest, unless the bounds leave no room for the sign.
fn signed(text: &str, [bottom, top]: [f64; 2]) -> Option<(f64, &str)> {
    match text.chars().next() {
        Some('-') if bottom >= 0.0 => None,
        Some('+') if top < 0.0 => None,
        Some('-') => Some((-1.0, &text[1..])),
        Some('+') => Some((1.0, &text[1..])),
        _ => Some((1.0, text)),
    }
}

/// How many digits a number has before its point.
fn size(v: f64) -> usize {
    let v = v.abs();
    if v < 10.0 { 1 } else { v.log10().floor() as usize + 1 }
}

fn whole(text: &str, bounds: [f64; 2], group: char) -> State {
    let Some((sign, rest)) = signed(text, bounds) else { return State::Invalid };
    let Some((plain, sound)) = digits(rest, group) else { return State::Invalid };
    if plain.is_empty() || rest.ends_with(group) {
        return State::Intermediate;
    }
    let v = sign * plain.parse().unwrap_or(f64::INFINITY);
    let [bottom, top] = bounds;
    let state = if v >= bottom && v <= top {
        State::Acceptable
    } else if v < 0.0 && v < bottom || v >= 0.0 && v > top && -v < bottom && plain.len() > size(top) {
        State::Invalid
    } else {
        State::Intermediate
    };
    // Parted digits aren't done until they are parted right.
    if sound { state } else { state.min(State::Intermediate) }
}

fn real(text: &str, bounds: [f64; 2], decimals: Option<usize>, scientific: bool, [point, group]: [char; 2]) -> State {
    let Some((sign, rest)) = signed(text, bounds) else { return State::Invalid };
    let (number, exponent) = match rest.split_once(['e', 'E']) {
        Some((n, e)) if scientific => (n, Some(e)),
        Some(_) => return State::Invalid,
        None => (rest, None),
    };
    let (before, after) = number.split_once(point).unwrap_or((number, ""));
    let Some((before, sound)) = digits(before, group) else { return State::Invalid };
    if !after.bytes().all(|b| b.is_ascii_digit()) || decimals.is_some_and(|d| after.len() > d) {
        return State::Invalid;
    }
    let power = exponent.map(|e| e.strip_prefix(['+', '-']).unwrap_or(e));
    if power.is_some_and(|p| !p.bytes().all(|b| b.is_ascii_digit())) {
        return State::Invalid;
    }
    if before.is_empty() && after.is_empty() || power == Some("") || !sound {
        return State::Intermediate;
    }
    let plain = format!("{before}.{after}e{}", exponent.unwrap_or("0"));
    let v = sign * plain.parse().unwrap_or(f64::INFINITY);
    let [bottom, top] = bounds;
    if v >= bottom && v <= top {
        State::Acceptable
    } else if scientific || size(v) <= size(bottom).max(size(top)) {
        State::Intermediate
    } else {
        State::Invalid
    }
}

#[derive(Default)]
struct Expression(RefCell<Option<(DFA, Cache)>>);

impl Expression {
    fn validate(&self, text: &str) -> State {
        let mut held = self.0.borrow_mut();
        let Some((dfa, cache)) = held.as_mut() else { return State::Acceptable };
        let run = |dfa: &DFA, cache: &mut Cache| {
            let mut s = dfa.start_state_forward(cache, &Input::new(text)).ok()?;
            for &b in text.as_bytes() {
                s = dfa.next_state(cache, s, b).ok()?;
                if s.is_dead() {
                    return Some(State::Invalid);
                }
            }
            let end = dfa.next_eoi_state(cache, s).ok()?;
            Some(if end.is_match() { State::Acceptable } else { State::Intermediate })
        };
        run(dfa, cache).unwrap_or(State::Intermediate)
    }
}

impl Native for Expression {
    fn begin(&self, o: &Obj) {
        o.set_quiet(regexp::EXPRESSION, o.engine().js().regexp("(?:)", ""));
    }

    fn changed(&self, o: &Obj, slot: Slot, _: &Value) {
        let part = |name| match o.get(slot) {
            Value::Js(r) => o.engine().js().get(&r, name).text(),
            _ => "".into(),
        };
        let (source, flags) = (part("source"), part("flags"));
        match automaton(&source, &flags) {
            Ok(made) => *self.0.borrow_mut() = made,
            Err(e) => {
                o.warn(&format!("regularExpression: {source}: {e}"));
                self.0.take();
            }
        }
        tell(o);
    }
}

/// Follows the whole text through the expression, so that it also says whether more could still match.
fn automaton(source: &str, flags: &str) -> Result<Option<(DFA, Cache)>, String> {
    if source.is_empty() || source == "(?:)" {
        return Ok(None);
    }
    let config = DFA::config().match_kind(MatchKind::All);
    let syntax = syntax::Config::new()
        .case_insensitive(flags.contains('i'))
        .multi_line(flags.contains('m'))
        .dot_matches_new_line(flags.contains('s'));
    let pattern = format!("\\A(?:{})\\z", translated(source));
    let dfa = DFA::builder().configure(config).syntax(syntax).build(&pattern).map_err(|e| {
        let mut e: &dyn std::error::Error = &e;
        while let Some(inner) = e.source() {
            e = inner;
        }
        e.to_string().replace('\n', " ")
    })?;
    let cache = dfa.create_cache();
    Ok(Some((dfa, cache)))
}

/// JavaScript's notation in that of the regex crate, where they differ.
fn translated(source: &str) -> String {
    let mut out = String::with_capacity(source.len());
    let mut within = false;
    let mut chars = source.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.next() {
                Some('d') if within => out += "0-9",
                Some('d') => out += "[0-9]",
                Some('D') if !within => out += "[^0-9]",
                Some('w') if within => out += "0-9A-Za-z_",
                Some('w') => out += "[0-9A-Za-z_]",
                Some('W') if !within => out += "[^0-9A-Za-z_]",
                Some('u') if chars.peek() == Some(&'{') => out += "\\x",
                Some('u') => {
                    let hex: String = chars.by_ref().take(4).collect();
                    out += &format!("\\x{{{hex}}}");
                }
                // Signs the regex crate doesn't let one escape.
                Some(c) if !c.is_ascii_alphanumeric() && !c.is_ascii_punctuation() => out.push(c),
                Some(c) => out.extend(['\\', c]),
                None => out += "\\\\",
            },
            '[' if within => out += "\\[",
            '&' | '~' if within => out.extend(['\\', c]),
            '[' | ']' => {
                within = c == '[';
                out.push(c);
            }
            c => out.push(c),
        }
    }
    out
}

pub(crate) fn register(e: &dux_engine::Engine) {
    e.register(
        "QtQuick",
        &[],
        &[
            ("IntValidator", &INT_VALIDATOR),
            ("DoubleValidator", &DOUBLE_VALIDATOR),
            ("RegularExpressionValidator", &REGEXP_VALIDATOR),
        ],
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_as_qt_takes_them() {
        const INF: f64 = f64::INFINITY;
        let ints = [[-2_147_483_648.0, 2_147_483_647.0], [-5.0, 300.0], [5.0, 120.0], [0.0, 10.0], [-300.0, -20.0]];
        let reals = [
            ([-INF, INF], None, true),
            ([-INF, INF], None, false),
            ([0.0, 10.0], Some(2), true),
            ([0.0, 10.0], Some(2), false),
            ([-1.0, 1000.0], None, false),
            ([-1.0, 1000.0], None, true),
            ([-10.0, 99.5], Some(2), false),
            ([5.0, 1000.0], Some(0), false),
            ([-300.0, -20.0], Some(1), false),
            ([0.5, 1.0], Some(3), true),
        ];
        let mut wrong = Vec::new();
        for row in include_str!("../tests/data/validators.txt").lines().skip(1) {
            let (want, text) = row.split_once('\t').unwrap();
            let got: String = ints
                .iter()
                .map(|b| whole(text, *b, ','))
                .chain(reals.iter().map(|(b, d, s)| real(text, *b, *d, *s, ['.', ','])))
                .map(|s| char::from(b'0' + s as u8))
                .collect();
            if got != want {
                wrong.push(format!("{text:?}\n  {want}\n  {got}"));
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    #[test]
    fn expressions() {
        let states = |source, flags, texts: &[&str]| -> String {
            let e = Expression(RefCell::new(automaton(source, flags).unwrap()));
            texts.iter().map(|t| char::from(b'0' + e.validate(t) as u8)).collect()
        };
        assert_eq!(states("[a-c]{2,4}\\d?", "", &["", "a", "ab", "abc1", "abc12", "x"]), "112200");
        assert_eq!(states("^#?[\\da-f]*$", "i", &["#", "#1F", "g", "1#"]), "2200");
        assert_eq!(states("yes|no", "", &["y", "ye", "yes", "yesn", "n"]), "11201");
        assert_eq!(states("foo", "m", &["x", "junk\nfoo", "foo\njunk", "foo"]), "0002");
        assert_eq!(states("\\u00e9\\/[[&]", "", &["é/", "é/["]), "12");
    }
}

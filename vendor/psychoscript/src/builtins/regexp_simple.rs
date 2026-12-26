//! The patterns programs write most, `/\s+/g`, `/\.desktop$/`, `/\b\w/g`: characters and classes in a row. One that
//! repeats or may be missing has nothing in common with what can follow it, so the most it takes is always right:
//! ASCII text is matched without ever going back, and without an executor.

use std::ops::Range;

use regress::Spent;

const MOST_AGAIN: usize = 1 << 20;

/// The ASCII characters an item takes, a bit each.
type Class = u128;

const DIGIT: Class = span(b'0', b'9');
const WORD: Class = DIGIT | span(b'a', b'z') | span(b'A', b'Z') | bit(b'_');
const SPACE: Class = span(9, 13) | bit(b' ');

const fn bit(c: u8) -> Class {
    1 << c
}

const fn span(from: u8, to: u8) -> Class {
    (Class::MAX >> (127 - (to - from))) << from
}

struct Item {
    class: Class,
    optional: bool,
    repeats: bool,
}

pub(super) struct Simple {
    items: Box<[Item]>,
    /// How many of them have to be there.
    least: usize,
    /// `^` and a `\b` in front, `$` at the end.
    start: bool,
    edge: bool,
    end: bool,
}

/// What an escape stands for, and whether that is one character.
fn escape(c: u8) -> Option<(Class, bool)> {
    Some(match c {
        b'd' => (DIGIT, false),
        b'D' => (!DIGIT, false),
        b'w' => (WORD, false),
        b'W' => (!WORD, false),
        b's' => (SPACE, false),
        b'S' => (!SPACE, false),
        b'n' => (bit(b'\n'), true),
        b'r' => (bit(b'\r'), true),
        b't' => (bit(b'\t'), true),
        b'f' => (bit(12), true),
        b'v' => (bit(11), true),
        c if c.is_ascii_punctuation() && c != b'_' => (bit(c), true),
        _ => return None,
    })
}

/// `class` with both cases of its letters.
fn any_case(class: Class) -> Class {
    let upper = span(b'A', b'Z');
    class | (class & upper) << 32 | (class >> 32) & upper
}

/// One member of a class in brackets, taken off `p`.
fn member(p: &mut &[u8]) -> Option<(Class, bool)> {
    let c = *p.first()?;
    let (m, n) = match c {
        b'\\' => (escape(*p.get(1)?)?, 2),
        _ => ((bit(c), true), 1),
    };
    *p = &p[n..];
    Some(m)
}

/// The class in brackets, taken off `p` up to its `]`.
fn class(p: &mut &[u8], fold: bool) -> Option<Class> {
    let negated = take(p, b"^");
    if p.first() == Some(&b']') {
        return None;
    }
    let mut all = 0;
    while !take(p, b"]") {
        let (from, one) = member(p)?;
        if p.first() == Some(&b'-') && p.get(1).is_some_and(|c| *c != b']') {
            *p = &p[1..];
            let (to, other) = member(p)?;
            if !one || !other || from > to {
                return None;
            }
            all |= span(from.trailing_zeros() as u8, to.trailing_zeros() as u8);
        } else {
            all |= from;
        }
    }
    if fold {
        all = any_case(all);
    }
    Some(if negated { !all } else { all })
}

#[inline(always)]
fn takes(class: Class, c: u8) -> bool {
    class >> (c & 127) & 1 != 0
}

fn take(p: &mut &[u8], what: &[u8]) -> bool {
    let rest = p.strip_prefix(what);
    *p = rest.unwrap_or(p);
    rest.is_some()
}

impl Simple {
    /// `None` for a pattern that takes more.
    pub(super) fn new(pattern: &str, flags: &str) -> Option<Simple> {
        if !pattern.is_ascii() || !flags.bytes().all(|f| matches!(f, b'g' | b'i')) {
            return None;
        }
        let fold = flags.contains('i');
        let p = &mut pattern.as_bytes();
        let start = take(p, b"^");
        let edge = take(p, b"\\b");
        let (mut items, mut end) = (Vec::new(), false);
        while let Some(&c) = p.first() {
            *p = &p[1..];
            if c == b'$' {
                end = true;
                break;
            }
            let class = match c {
                b'\\' => {
                    let (item, one) = escape(*p.first()?)?;
                    *p = &p[1..];
                    if one && fold { any_case(item) } else { item }
                }
                b'[' => class(p, fold)?,
                b'.' => !(bit(b'\n') | bit(b'\r')),
                b'(' | b')' | b']' | b'{' | b'}' | b'|' | b'*' | b'+' | b'?' | b'^' => return None,
                c if fold => any_case(bit(c)),
                c => bit(c),
            };
            let (any, some, one) = (take(p, b"*"), take(p, b"+"), take(p, b"?"));
            if usize::from(any) + usize::from(some) + usize::from(one) > 1 {
                return None;
            }
            // Up to one that has to be there, each may be what follows.
            for before in items.iter_mut().rev() {
                let before: &mut Item = before;
                if (before.optional || before.repeats) && before.class & class != 0 {
                    return None;
                }
                if !before.optional {
                    break;
                }
            }
            items.push(Item {
                class,
                optional: any || one,
                repeats: any || some,
            });
        }
        let least = items.iter().filter(|i| !i.optional).count();
        (p.is_empty() && least > 0).then(|| Simple {
            items: items.into(),
            least,
            start,
            edge,
            end,
        })
    }

    /// Where the match that starts at `at` ends, or else what is no part of one.
    fn end_of(&self, text: &[u8], at: usize) -> Result<usize, usize> {
        let mut to = at;
        for item in &self.items {
            let here = |to: usize| text.get(to).is_some_and(|c| takes(item.class, *c));
            if here(to) {
                to += 1;
                while item.repeats && here(to) {
                    to += 1;
                }
            } else if !item.optional {
                return Err(to);
            }
        }
        Ok(to)
    }

    /// The first match in the ASCII text from `from` on, never an empty one. `Spent` if this looked at too much of the
    /// text again and again, as for `/a*b/` in a long row of `a`: nothing stops it at a time limit.
    pub(super) fn find(&self, text: &[u8], from: usize) -> Result<Option<Range<usize>>, Spent> {
        let Some(last) = text.len().checked_sub(self.least) else {
            return Ok(None);
        };
        let mut again = 0;
        let fixed = self.items.iter().all(|i| !i.optional && !i.repeats);
        let mut at = if self.end && fixed { from.max(last) } else { from };
        while at <= last && !(self.start && at > 0) {
            if !self.edge || (at > 0 && takes(WORD, text[at - 1])) != takes(WORD, text[at]) {
                let to = match self.end_of(text, at) {
                    Ok(to) if !self.end || to == text.len() => return Ok(Some(at..to)),
                    // None that starts later in a run of one class gets further than the run.
                    Ok(to) if self.items.len() == 1 => {
                        at = to;
                        continue;
                    }
                    Ok(to) | Err(to) => to,
                };
                again += to - at;
                if again > MOST_AGAIN {
                    return Err(Spent);
                }
            }
            at += 1;
        }
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::Simple;

    /// At every index, what the engine for all patterns finds.
    #[test]
    fn finds_what_the_full_engine_finds() {
        let texts = [
            "",
            "a",
            "org.example.Some_App-12.desktop",
            "x.desktop.desktop",
            "  two  words \t\n",
            "<b>Tom & \"Jerry\"</b>",
            "aaab aab ab b",
            "A-Z a-z 0-9 _ ^ ] \\",
            "\r\nline\r\n",
        ];
        let patterns = [
            r"\.desktop$", r"[_-]+", r"\s+", r"\s+$", r"^\s+", r"\b\w", r"\b[a-z]+", r"^org\.", r"[^a-z0-9]",
            r"[^a-z0-9]+$", r"a+", r"ab", r"aab+", r".", r".+", r".+$", r"[a\-z]", r"[\w.]+", r"[\]^]", r"\W",
            r"\S+", r"\D+$", r"[A-Z]", r"[Z-a]+", r"\r\n", r"&", r"\/b", r"^a$", r"[\d-]+", r"\b-", r"[^\s]+",
            r"^\s*#", r"\s*,", r"\w+-\w+", r"x?\.", r"[a-z]*[A-Z]?[_-]", r"a?b?c", r"\s*\w+$", r"&?<\/?b>", r"-?\d+",
        ];
        for pattern in patterns.into_iter().step_by(if cfg!(miri) { 7 } else { 1 }) {
            for flags in ["", "i"] {
                let full = regress::Regex::with_flags(pattern, flags).unwrap();
                let Some(own) = Simple::new(pattern, flags) else {
                    // The one whose classes only differ in case.
                    assert_eq!((pattern, flags), (r"[a-z]*[A-Z]?[_-]", "i"));
                    continue;
                };
                for text in texts {
                    for from in 0..=text.len() {
                        assert_eq!(
                            own.find(text.as_bytes(), from),
                            Ok(full.find_from(text, from).next().map(|m| m.range())),
                            "/{pattern}/{flags} in {text:?} at {from}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn leaves_the_rest_to_the_full_engine() {
        for pattern in [
            "", "^", "$", r"\b", "a*", "a?", "a+?", "a*?b", "a*a", "a?b?a", r"\w+[a-z]", "a**b", "a{2}", "a|b", "(a)", r"\1", r"\x41", r"\u0041", "[]",
            "[^]", r"[\b]", r"[\w-a]", "[z-a]", "[a", "é", "a$b", r"\cA", r"\k", r"\B", "(?=a)", r"a\b",
        ] {
            assert!(Simple::new(pattern, "").is_none(), "{pattern}");
        }
        for flags in ["m", "s", "u", "v", "y", "d"] {
            assert!(Simple::new("a", flags).is_none(), "{flags}");
        }
    }
}

//! `TextInput.inputMask`: a text of fixed places, each filled with one kind of character or blank.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Case {
    AsTyped,
    Upper,
    Lower,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Place {
    /// Always there. The caret passes over it.
    Fixed(char),
    /// Takes what the mask's letter stands for. A capital one has to be filled.
    Free { kind: u8, required: bool, case: Case },
}

#[derive(Debug)]
pub struct Mask {
    places: Vec<Place>,
    blank: char,
}

impl Mask {
    pub fn parse(mask: &str) -> Option<Self> {
        // What follows a `;` shows in empty places.
        let (mask, blank) = match mask.rsplit_once(';') {
            Some((m, b)) if !m.ends_with('\\') => (m, b.chars().next().unwrap_or(' ')),
            _ => (mask, ' '),
        };
        let (mut places, mut case) = (Vec::new(), Case::AsTyped);
        let mut chars = mask.chars();
        while let Some(c) = chars.next() {
            let (kind, required) = match c {
                '\\' => {
                    places.extend(chars.next().map(Place::Fixed));
                    continue;
                }
                '<' | '>' | '!' => {
                    case = match c {
                        '<' => Case::Lower,
                        '>' => Case::Upper,
                        _ => Case::AsTyped,
                    };
                    continue;
                }
                // Kept for later use by Qt.
                '[' | ']' | '{' | '}' => continue,
                'A' | 'N' | 'X' | 'H' | 'B' => (c as u8, true),
                'a' | 'n' | 'x' | 'h' | 'b' => (c as u8 - 32, false),
                '9' | 'D' => (c as u8, true),
                '0' => (b'9', false),
                'd' => (b'D', false),
                '#' => (b'#', false),
                _ => {
                    places.push(Place::Fixed(c));
                    continue;
                }
            };
            places.push(Place::Free { kind, required, case });
        }
        (!places.is_empty()).then_some(Self { places, blank })
    }

    pub fn places(&self) -> usize {
        self.places.len()
    }

    fn is_free(&self, i: usize) -> bool {
        matches!(self.places.get(i), Some(Place::Free { .. }))
    }

    fn accepted(place: Place, c: char) -> Option<char> {
        let Place::Free { kind, case, .. } = place else { return None };
        let fits = match kind {
            b'A' => c.is_alphabetic(),
            b'N' => c.is_alphanumeric(),
            b'9' => c.is_numeric(),
            b'D' => c.is_numeric() && c != '0',
            b'#' => c.is_numeric() || matches!(c, '+' | '-'),
            b'H' => c.is_ascii_hexdigit(),
            b'B' => matches!(c, '0' | '1'),
            _ => !c.is_control() && c != ' ',
        };
        fits.then(|| match case {
            Case::AsTyped => c,
            Case::Upper => c.to_uppercase().next().unwrap_or(c),
            Case::Lower => c.to_lowercase().next().unwrap_or(c),
        })
    }

    /// With every place blank.
    pub fn empty(&self) -> String {
        self.places.iter().map(|p| if let Place::Fixed(c) = p { *c } else { self.blank }).collect()
    }

    /// `text` with `range` of its places blank.
    pub fn cleared(&self, text: &str, range: std::ops::Range<usize>) -> String {
        let blank = |(i, c)| if range.contains(&i) && self.is_free(i) { self.blank } else { c };
        text.chars().enumerate().map(blank).collect()
    }

    /// Fills places from `at` on with what fits of `typed`. Gives the text and the place after the last one filled.
    pub fn filled(&self, text: &str, at: usize, typed: &str) -> (String, usize) {
        let mut out: Vec<char> = text.chars().collect();
        let mut i = at;
        for c in typed.chars() {
            let free = (i..self.places.len()).find(|&i| self.is_free(i) || self.places[i] == Place::Fixed(c));
            let Some(p) = free else { break };
            if let Some(c) = Self::accepted(self.places[p], c) {
                out[p] = c;
                i = p + 1;
            } else if let Some(p) = (p..self.places.len()).find(|&p| self.places[p] == Place::Fixed(c)) {
                // Typing what separates two parts goes on to the next one.
                i = p + 1;
            } else if let Some((p, c)) =
                (p..self.places.len()).find_map(|p| Some((p, Self::accepted(self.places[p], c)?)))
            {
                out[p] = c;
                i = p + 1;
            }
        }
        if i > at {
            i = self.next(i);
        }
        (out.into_iter().collect(), i)
    }

    /// The first free place from `at` on.
    pub fn next(&self, at: usize) -> usize {
        (at..self.places.len()).find(|&i| self.is_free(i)).unwrap_or(self.places.len())
    }

    pub fn previous(&self, at: usize) -> Option<usize> {
        (0..at).rev().find(|&i| self.is_free(i))
    }

    /// Where End leads from `at`: as far as the text is long without its blanks, like Qt, on to a free place.
    pub fn end(&self, text: &str, at: usize) -> usize {
        let len = self.stripped(text).chars().count();
        if len >= at { self.next(len) } else { (0..=len).rev().find(|&i| self.is_free(i)).unwrap_or(0) }
    }

    /// Without its blanks, as QML gets it.
    pub fn stripped(&self, text: &str) -> String {
        text.chars().enumerate().filter(|(i, c)| *c != self.blank || !self.is_free(*i)).map(|(_, c)| c).collect()
    }

    /// Every place that has to be filled is.
    pub fn is_complete(&self, text: &str) -> bool {
        text.chars().zip(&self.places).all(|(c, p)| c != self.blank || !matches!(p, Place::Free { required: true, .. }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_date() {
        let m = Mask::parse("00/00/00").unwrap();
        assert_eq!(m.empty(), "  /  /  ");
        assert_eq!(m.filled(&m.empty(), 0, "23"), ("23/  /  ".into(), 3));
        assert_eq!(m.filled(&m.empty(), 0, "7/8"), ("7 /8 /  ".into(), 4));
        assert_eq!(m.filled(&m.empty(), 0, "98x7654321").0, "98/76/54");
        assert_eq!(m.stripped("7 /8 /  "), "7/8/");
        assert_eq!(m.cleared("98/76/54", 1..4), "9 / 6/54");
    }

    #[test]
    fn letters_and_fixed_places() {
        let m = Mask::parse(">AA-<aa-!n9;#").unwrap();
        let (text, end) = m.filled(&m.empty(), 0, "bCdEfG1");
        assert_eq!((&*text, end, m.is_complete(&text)), ("BC-de-f1", 8, true));
        assert!(!m.is_complete("BC-de-f#"));
        assert_eq!(Mask::parse("HH:hh B\\A;_").unwrap().empty(), "__:__ _A");
        assert!(Mask::parse("").is_none());
    }
}

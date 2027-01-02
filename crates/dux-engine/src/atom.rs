//! Interned names. Comparing two is comparing two numbers.

use std::cell::RefCell;
use std::fmt;
use std::hash::BuildHasher;
use std::num::NonZeroU32;

use hashbrown::HashTable;
use rustc_hash::FxBuildHasher;

/// One more than its place in the table, so that an `Option` of it takes no more space.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Atom(NonZeroU32);

impl Default for Atom {
    fn default() -> Self {
        Self::at(0)
    }
}

macro_rules! known {
    ($($id:ident $name:literal),* $(,)?) => {
        #[allow(non_camel_case_types, clippy::upper_case_acronyms)]
        enum NameIndex { $($id),* }
        /// Names the engine itself compares with.
        pub mod known {
            use super::{Atom, NameIndex};
            $(pub const $id: Atom = Atom::at(NameIndex::$id as usize);)*
        }
        const KNOWN: &[&str] = &[$($name),*];
    };
}

known! {
    X "x", Y "y", Z "z", W "w", WIDTH "width", HEIGHT "height", LEFT "left", RIGHT "right", TOP "top",
    BOTTOM "bottom", R "r", G "g", B "b", A "a", HSV_HUE "hsvHue", HSV_SATURATION "hsvSaturation",
    HSV_VALUE "hsvValue", HSL_HUE "hslHue", HSL_SATURATION "hslSaturation", HSL_LIGHTNESS "hslLightness",
    VALID "valid", RGBA "rgba", FAMILY "family", FAMILIES "families", STYLE_NAME "styleName", BOLD "bold", WEIGHT "weight",
    ITALIC "italic", UNDERLINE "underline", OVERLINE "overline", STRIKEOUT "strikeout", POINT_SIZE "pointSize",
    PIXEL_SIZE "pixelSize", CAPITALIZATION "capitalization", LETTER_SPACING "letterSpacing",
    WORD_SPACING "wordSpacing", HINTING "hintingPreference", KERNING "kerning", PREFER_SHAPING "preferShaping",
    FEATURES "features", AXES "variableAxes", CONTEXT_MERGING "contextFontMerging",
    TYPOGRAPHIC_LINE "preferTypoLineMetrics", STRETCH "stretch", SCALAR "scalar", TYPE "type",
    AMPLITUDE "amplitude", OVERSHOOT "overshoot", PERIOD "period", BEZIER "bezierCurve", LENGTH "length", POP "pop",
    OBJECT_NAME "objectName", PARENT "parent", INDEX "index", MODEL "model", MODEL_DATA "modelData",
    HAS_MODEL_CHILDREN "hasModelChildren",
    TO_STRING "toString", TO_JSON "toJSON", VALUE_OF "valueOf", DESTROY "destroy", DEFAULT "default", COMPONENT "Component", NAME "name",
}

struct Table {
    /// Each bucket holds only the index into names. Compare the string there.
    by_name: HashTable<Atom>,
    /// Never freed: there are as many as the code of the documents has names.
    names: Vec<&'static str>,
    /// What is left of the page that new names go to. One by one, their allocations would take more than they do.
    page: &'static mut [u8],
    /// The names of an id, or of a member of any type.
    declared: Vec<bool>,
}

/// Copies a name to the page, or to a new one.
fn keep(page: &mut &'static mut [u8], name: &str) -> &'static str {
    const PAGE: usize = 1 << 12;
    if page.len() < name.len() {
        if name.len() > PAGE / 8 {
            return String::from(name).leak();
        }
        *page = vec![0; PAGE].leak();
    }
    let (place, left) = std::mem::take(page).split_at_mut(name.len());
    *page = left;
    place.copy_from_slice(name.as_bytes());
    std::str::from_utf8(place).expect("a copy of a name")
}

impl Default for Table {
    fn default() -> Self {
        let names = KNOWN.to_vec();
        let mut by_name = HashTable::with_capacity(names.len());
        for (i, name) in names.iter().enumerate() {
            by_name
                .insert_unique(FxBuildHasher.hash_one(name), Atom::at(i), |a| FxBuildHasher.hash_one(names[a.index()]));
        }
        let declared = vec![false; names.len()];
        Self { by_name, names, page: &mut [], declared }
    }
}

thread_local! {
    static TABLE: RefCell<Table> = RefCell::default();
}

impl Atom {
    const fn at(place: usize) -> Self {
        Self(NonZeroU32::MIN.saturating_add(place as u32))
    }

    /// Small, and another for each name.
    pub const fn number(self) -> u32 {
        self.0.get()
    }

    fn index(self) -> usize {
        self.0.get() as usize - 1
    }

    pub fn new(name: &str) -> Self {
        TABLE.with_borrow_mut(|t| {
            let hash = FxBuildHasher.hash_one(name);
            let names = &mut t.names;
            let entry =
                t.by_name.entry(hash, |a| names[a.index()] == name, |a| FxBuildHasher.hash_one(names[a.index()]));
            *entry
                .or_insert_with(|| {
                    let a = Self::at(names.len());
                    names.push(keep(&mut t.page, name));
                    t.declared.push(false);
                    a
                })
                .get()
        })
    }

    /// Notes that an id, a member or an included script goes by this name.
    pub(crate) fn declare(self) {
        TABLE.with_borrow_mut(|t| t.declared[self.index()] = true);
    }

    /// Whether anything in QML goes by this name. What nothing does can only be a global.
    pub(crate) fn is_declared(self) -> bool {
        TABLE.with_borrow(|t| t.declared[self.index()])
    }

    pub fn str(self) -> &'static str {
        TABLE.with_borrow(|t| t.names[self.index()])
    }

    /// Gives back what the table reserved for names still to come.
    pub(crate) fn compact() {
        TABLE.with_borrow_mut(|t| {
            t.names.shrink_to_fit();
            t.declared.shrink_to_fit();
        });
    }
}

impl fmt::Display for Atom {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.str())
    }
}

impl fmt::Debug for Atom {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}", self.str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn growth_keeps_predefined_and_declared_names() {
        let a = Atom::new("déjà vu");
        a.declare();
        for n in 0..4096 {
            Atom::new(&format!("field_{n}"));
        }
        assert_eq!(Atom::new("width"), known::WIDTH);
        assert_eq!(Atom::new("déjà vu"), a);
        assert!(Atom::new("déjà vu").is_declared());
        assert_eq!(a.str(), "déjà vu");
        let long = "long".repeat(2000);
        assert_eq!(Atom::new(&long).str(), long);
        assert_eq!(Atom::new("field_4095").str(), "field_4095");
    }
}

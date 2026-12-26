//! Why a document can't be used: its first mistake, or the way to one in what it uses. The order is Qt's.

use rustc_hash::FxHashSet;

use super::{Doc, What, told_first};
use crate::atom::Atom;
use crate::engine::Engine;
use crate::error::Error;
use crate::link::{Origin, TypeLoc};
use dux_qml::Word;
use dux_qml::unit::{Binding, Bound, Pos};

impl Engine {
    /// `seen` are the documents looked at. All of them are sound if this gives nothing.
    pub(crate) fn faults(&self, url: Atom, seen: &mut FxHashSet<Atom>) -> Vec<Error> {
        if self.is_sound(url) || !seen.insert(url) {
            return Vec::new();
        }
        match self.known_doc(url) {
            Some(Ok(doc)) => doc.faults(self, seen),
            Some(Err(e)) => vec![e],
            None => Vec::new(),
        }
    }
}

impl Doc {
    fn faults(&self, engine: &Engine, seen: &mut FxHashSet<Atom>) -> Vec<Error> {
        let fail = |message: String, pos| Error::new(message).at(&self.0.url, pos);
        if self.0.script_kind.is_some() {
            return Vec::new();
        }
        let scripts = self.check_scripts(&mut Vec::new());
        if !scripts.is_empty() {
            return scripts;
        }
        let mut through = |name: &str, url, pos| {
            let inner = engine.faults(url, seen);
            let first = (!inner.is_empty()).then(|| fail(format!("Type {name} unavailable"), pos));
            first.into_iter().chain(inner).collect::<Vec<_>>()
        };
        for (name, url) in self.singletons() {
            let faults = through(name.str(), url, Pos::default());
            if !faults.is_empty() {
                return faults;
            }
        }
        let own = engine.mistakes(&self.0.url);
        for i in 0..self.0.unit.object_count() as u32 {
            let Some(o) = self.0.unit.place(i) else { continue };
            let faults = match self.named(&self.type_name(&o.ty), o.pos) {
                Ok(loc) if self.is_itself(loc) => {
                    vec![fail(format!("{} is instantiated recursively", o.ty.name), o.pos)]
                }
                Ok(TypeLoc::Qml(Origin { url, .. })) if url != self.0.atom => match o.ty.qualifier {
                    Some(q) => through(&format!("{q}.{}", o.ty.name), url, o.pos),
                    None => through(&o.ty.name, url, o.pos),
                },
                Ok(_) => Vec::new(),
                Err(e) => vec![e],
            };
            if !faults.is_empty() {
                return faults;
            }
            // Reading all of an object costs more, and a broken type here is a mistake of the document too.
            if own.is_empty() {
                continue;
            }
            let Ok(o) = self.object(i) else { continue };
            for b in o.bindings.iter().filter(|b| b.name.starts_with(char::is_uppercase)) {
                if let (Bound::Group(_), Some(TypeLoc::Qml(Origin { url, .. }))) =
                    (&b.value, self.find_type(None, self.name_of(b.name)))
                {
                    let faults = through(&b.name, url, b.pos);
                    if !faults.is_empty() {
                        return faults;
                    }
                }
            }
        }
        if self.inline_cycle() {
            return vec![fail("Inline components form a cycle!".into(), Pos::default())];
        }
        // What came from another document only matters once it is used.
        let own = own.into_iter().filter(|e| e.url.as_ref().is_none_or(|url| *url == self.0.url)).collect::<Vec<_>>();
        self.first_told(&own).into_iter().cloned().collect()
    }

    /// The first of these mistakes, which are one for each object at most, on the way through the objects.
    fn first_told<'a>(&self, own: &'a [Error]) -> Option<&'a Error> {
        if own.len() < 2 {
            return own.first();
        }
        let roots = (0..self.0.components.len() as u32).rev().filter_map(|c| {
            // An inline component comes before the document it is in.
            self.component(c).filter(|c| c.name.is_some() || c.root == 0).map(|c| c.root)
        });
        roots.into_iter().find_map(|root| self.first_in(root, own, None)).or(own.first())
    }

    /// `end` is where what comes after the object begins.
    fn first_in<'a>(&self, object: u32, own: &'a [Error], end: Option<Pos>) -> Option<&'a Error> {
        let o = self.object(object).ok()?;
        own.iter().find(|e| place(e) == o.pos).or_else(|| self.first_among(&o.bindings, own, end))
    }

    fn first_among<'a>(&self, bindings: &[Binding<Word>], own: &'a [Error], end: Option<Pos>) -> Option<&'a Error> {
        told_first(bindings).find_map(|b| {
            let next = bindings.iter().map(|b| b.pos).filter(|p| *p > b.pos).min().or(end);
            let mine = |e: &&Error| place(e) >= b.pos && next.is_none_or(|next| place(e) < next);
            self.first_given(&b.value, own, next).or_else(|| own.iter().find(mine))
        })
    }

    fn first_given<'a>(&self, value: &Bound<Word>, own: &'a [Error], end: Option<Pos>) -> Option<&'a Error> {
        match value {
            Bound::Object(object) | Bound::On(object) => self.first_in(*object, own, end),
            Bound::List(items) => items.iter().enumerate().find_map(|(i, item)| {
                let next = items.get(i + 1).and_then(|next| match next {
                    Bound::Object(o) => self.0.unit.place(*o).map(|o| o.pos),
                    _ => None,
                });
                self.first_given(item, own, next.or(end))
            }),
            Bound::Group(inner) => self.first_among(inner, own, end),
            _ => None,
        }
    }

    /// What is wrong with the way it uses itself, and the singletons it imports that can't be read.
    pub(super) fn check_uses(&self) -> Vec<Error> {
        let Ok(engine) = self.engine() else { return Vec::new() };
        let mut errors: Vec<_> = self.singletons().filter_map(|(_, url)| engine.expect_doc(url).err()).collect();
        for i in 0..self.0.unit.object_count() as u32 {
            if let Some(o) = self.0.unit.place(i)
                && self.named(&self.type_name(&o.ty), o.pos).is_ok_and(|loc| self.is_itself(loc))
            {
                errors.push(Error::new(format!("{} is instantiated recursively", o.ty.name)).at(&self.0.url, o.pos));
            }
        }
        if self.inline_cycle() {
            errors.push(Error::new("Inline components form a cycle!").at(&self.0.url, Pos::default()));
        }
        errors
    }

    fn is_itself(&self, loc: TypeLoc) -> bool {
        matches!(loc, TypeLoc::Qml(Origin { url, inline: None }) if url == self.0.atom)
    }

    /// Those that the `qmldir` of an imported folder names. They load with the document, used or not.
    fn singletons(&self) -> impl Iterator<Item = (Atom, Atom)> {
        let dirs = self.0.imports.iter().filter_map(|i| match &i.what {
            What::Dir(d) => Some(d),
            _ => None,
        });
        dirs.flat_map(|d| d.singletons.iter().copied()).filter(|(_, url)| *url != self.0.atom)
    }

    /// Whether an inline component has itself somewhere in it.
    fn inline_cycle(&self) -> bool {
        if !self.has_inline_components() {
            return false;
        }
        let count = self.0.components.len();
        let mut uses = vec![Vec::new(); count];
        for i in 0..self.0.unit.object_count() as u32 {
            let mut within = Some(self.0.unit.component_of(i));
            while let Some(c) = within.and_then(|c| self.component(c)).filter(|c| c.name.is_none()) {
                within = c.outer;
            }
            if let (Some(within), Some(o)) = (within, self.0.unit.place(i))
                && o.ty.qualifier.is_none()
                && let Some(used) = self.inline_component(self.name_of(o.ty.name))
            {
                uses[within as usize].push(used as usize);
            }
        }
        // Without those that use nothing, over and over, only cycles and what leads to them remain.
        let mut left: Vec<usize> = (0..count).collect();
        loop {
            let before = left.len();
            let now = left.clone();
            left.retain(|c| uses[*c].iter().any(|used| now.contains(used)));
            if left.len() == before {
                return before > 0;
            }
        }
    }
}

fn place(e: &Error) -> Pos {
    Pos { line: e.line, column: e.column }
}

//! Gives back what an engine holds without need, in steps that leave room for events in between.
use crate::link::Doc;
use crate::{Atom, Engine, Obj, WeakObj};

/// One run over an engine that is still. It holds no object: what ends meanwhile, ends as always.
pub struct Tidy {
    /// Whose spare room is still to go, along with that of what they own.
    objects: Vec<WeakObj>,
    /// Whose code and plans are still to go, where nothing needs them.
    docs: Vec<Doc>,
    /// What only something new would need goes too. Of all documents, once more for the types: one may have been the
    /// last use of another.
    unused: bool,
    pools: bool,
}

impl Tidy {
    /// For the tree of `root` and the singletons. `unused` is after a window closed: what was linked for
    /// components that have no instance goes, and the room kept for new rows.
    pub fn new(engine: &Engine, root: Option<&Obj>, unused: bool) -> Self {
        // Singletons are in no tree, and they have the longest lists: everything reads the theme.
        let singletons = engine.singletons();
        let objects = root.into_iter().chain(&singletons).map(Obj::downgrade);
        Self { objects: objects.collect(), docs: engine.linked(), unused, pools: true }
    }

    /// Goes on for as long as `more` holds. Says whether anything is left to do.
    pub fn go_on(&mut self, engine: &Engine, more: impl Fn() -> bool) -> bool {
        let mut n = 0_u32;
        while let Some(o) = self.objects.pop() {
            if let Some(o) = o.upgrade().filter(|o| !o.is_destroyed()) {
                o.compact();
                o.each_owned(|o| self.objects.push(o.downgrade()));
            }
            // One takes about as long as asking for the time.
            n += 1;
            if n.is_multiple_of(32) && !more() {
                return true;
            }
        }
        while let Some(doc) = self.docs.pop() {
            engine.js().release_code(&doc, None);
            if self.unused {
                doc.release_plans();
            }
            if !more() {
                return true;
            }
        }
        if std::mem::take(&mut self.pools) {
            // Rows that come and go while a window is open are made in it.
            if self.unused {
                engine.buffers().release_all();
            }
            Atom::compact();
            engine.js().tighten();
            if !more() {
                return true;
            }
        }
        while self.unused {
            // A type keeps its base.
            self.unused = engine.linked().iter().filter(|d| d.release_types()).count() > 0;
            if !more() {
                return self.unused;
            }
        }
        false
    }
}

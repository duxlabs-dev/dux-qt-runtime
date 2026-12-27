use std::mem::swap;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::rc::Weak;

use rune_image::pixels::{Held, ImageAtlas};
use rune_paint::Kind;
use rune_text::fonts::collection::FontCollection;
use rune_text::fonts::{face_weights, shared_fonts::SharedDefaultFonts};
use rune_text::{FontSmoothing, TextSystem};

use super::*;

pub(super) struct Pool {
    text: RefCell<Box<TextSystem>>,
    register: fn(&[u64], Vec<FontBlob>),
    trees: RefCell<Vec<Weak<Residency>>>,
}

pub struct Residency {
    pages: Cell<u32>,
    images: RefCell<Vec<Held>>,
    untracked: Cell<bool>,
    stale: Cell<bool>,
    wake: Box<dyn Fn()>,
}

impl Residency {
    pub fn record(&self, instances: &[Instance], images: &[Held]) {
        let mut pages = 0;
        let mut placed = 0;
        for i in instances {
            match i.kind() {
                Some(Kind::Glyph) => pages |= 1 << (i.params[2] as u32).min(31),
                Some(Kind::Image) => placed += 1,
                _ => {}
            }
        }
        self.pages.set(pages);
        images.clone_into(&mut self.images.borrow_mut());
        self.untracked.set(placed > images.len());
    }

    pub fn take_stale(&self) -> bool {
        self.stale.take()
    }

    fn expire(&self) {
        if !self.stale.replace(true) {
            (self.wake)();
        }
    }
}

fn register(gone: &[u64], fonts: Vec<FontBlob>) {
    let mut shared = SharedDefaultFonts::global().clone_parts();
    if !gone.is_empty() {
        forget(&mut shared.collection, gone);
    }
    for font in fonts {
        face_weights::register_blob_normalized(&mut shared.collection, &mut shared.family_aliases, font);
    }
    shared.state.bump_mutation_epoch();
}

fn forget(fonts: &mut FontCollection, blobs: &[u64]) {
    for id in fonts.family_ids() {
        let faces = fonts.family(id).map(|family| family.fonts().to_vec()).unwrap_or_default();
        for face in faces.iter().filter(|face| blobs.contains(&face.blob().id())) {
            fonts.unregister_font(id, face.width(), face.style(), face.weight());
        }
    }
}

impl Pool {
    pub(super) fn font(&self, data: FontBlob, gone: &[u64], again: Vec<FontBlob>) {
        (self.register)(gone, [data].into_iter().chain(again).collect());
        self.expire(|_| true);
    }

    fn visit(&self, mut f: impl FnMut(&Rc<Residency>)) {
        self.trees.borrow_mut().retain(|weak| {
            let Some(tree) = weak.upgrade() else { return false };
            f(&tree);
            true
        });
    }

    fn expire(&self, mut affected: impl FnMut(&Residency) -> bool) {
        let mut pending = Vec::new();
        self.visit(|tree| {
            if affected(tree) && !tree.stale.get() {
                pending.push(tree.clone());
            }
        });
        for tree in pending {
            tree.expire();
        }
    }

    pub(super) fn pinned(&self) -> u32 {
        let mut pages = 0;
        self.visit(|tree| pages |= tree.pages.get());
        pages
    }
}

impl RuneText {
    fn pool(&self) -> &Pool {
        self.native.get_or_init(|| {
            register(&[], self.fonts.borrow().app_blobs().collect());
            let mut text = Box::<TextSystem>::default();
            if Rules::HERE == Rules::CoreText {
                text.set_font_smoothing(FontSmoothing::Off);
            }
            Box::new(Pool { text: RefCell::new(text), trees: RefCell::default(), register })
        })
    }

    pub(crate) fn images(&self) -> &Rc<RefCell<ImageAtlas>> {
        self.images.get_or_init(Default::default)
    }

    pub fn residency(&self, wake: impl Fn() + 'static) -> Rc<Residency> {
        let tree = Rc::new(Residency {
            pages: Cell::default(),
            images: RefCell::default(),
            untracked: Cell::default(),
            stale: Cell::default(),
            wake: Box::new(wake),
        });
        self.pool().trees.borrow_mut().push(Rc::downgrade(&tree));
        tree
    }

    pub(crate) fn hold_images(&self) -> bool {
        let Some(pool) = self.native.get() else { return false };
        let mut untracked = false;
        let atlas = self.images();
        pool.expire(|tree| {
            untracked |= tree.untracked.get();
            !atlas.borrow_mut().hold_all(&tree.images.borrow())
        });
        untracked
    }

    pub fn with_native<R, T>(
        &self,
        runtime: &mut R,
        keeps_text: bool,
        parts: fn(&mut R) -> (&mut TextSystem, &mut ImageAtlas),
        draw: impl FnOnce(&mut R) -> T,
    ) -> T {
        let pool = self.pool();
        let mut text = pool.text.borrow_mut();
        let mut painter = self.painter.borrow_mut();
        let mut images = self.images().borrow_mut();
        let before = painter.atlas.page_gens();
        let mut trade = |runtime: &mut R| {
            let (local, atlas) = parts(runtime);
            swap(atlas, &mut images);
            swap(&mut local.atlas, &mut painter.atlas);
            if !keeps_text {
                swap(local, &mut text);
                swap(&mut local.atlas, &mut text.atlas);
            }
        };
        trade(runtime);
        let drawn = catch_unwind(AssertUnwindSafe(|| draw(runtime)));
        trade(runtime);
        let after = painter.atlas.page_gens();
        let mut changed = 0;
        for (page, (a, b)) in before.into_iter().zip(after).enumerate() {
            if a != 0 && a != b {
                changed |= 1 << page.min(31);
            }
        }
        if changed != 0 {
            self.relit.set(true);
            drop((images, painter, text));
            pool.expire(|tree| tree.pages.get() & changed != 0);
        }
        drawn.unwrap_or_else(|e| resume_unwind(e))
    }
}

#[test]
fn same_font_backing_before_and_after_first_frame() {
    let text = RuneText::new();
    let collection = SharedDefaultFonts::global().clone_parts().collection;
    let add = |name| {
        let path = tests::font_dir().join(name);
        let blob = FontBlob::from_vec(std::fs::read(path).unwrap());
        let id = blob.id();
        text.add(blob).unwrap();
        id
    };
    let first = add("google-sans-flex/GoogleSansFlex.ttf");
    assert!(collection.blob_by_id(first).is_none());
    text.begin_frame(0);
    assert!(text.native.get().is_none());
    assert!(text.images.get().is_none());
    let mut local = (TextSystem::default(), ImageAtlas::default());
    text.with_native(&mut local, false, |(t, a)| (t, a), |_| ());
    assert!(collection.blob_by_id(first).is_some());
    let next = add("google-sans-flex/GoogleSansFlex-500.ttf");
    assert!(collection.blob_by_id(next).is_some());
}

#[test]
fn a_font_wake_can_register_another_tree() {
    let text = Rc::new(RuneText::new());
    let owner = text.clone();
    let first = text.residency(move || {
        let next = owner.residency(|| {});
        assert!(!next.take_stale());
    });
    let path = tests::font_dir().join("google-sans-flex/GoogleSansFlex.ttf");
    text.add(FontBlob::from_vec(std::fs::read(path).unwrap())).unwrap();
    assert!(first.take_stale());
}

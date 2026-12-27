use super::*;
use crate::native::{QmlLazy, QmlRows};

const CARDS: usize = 50;

pub(super) fn register(engine: &Engine) {
    Feed::register(engine, "Test.Native");
    let card = r##"
        import QtQuick
        Rectangle {
            required property string name
            readonly property int number: Number(name)
            property bool isOpen: false
            implicitHeight: (isOpen ? 60 : 20) + number % 5 * 10
            color: number % 2 ? "#0000ff" : "#ff0000"
            activeFocusOnTab: true
        }
    "##;
    engine.register_embedded("Test.Native", "Card", "qrc:/Card.qml", card);
    let big = card.replace("? 60 : 20", "? 60 : 90");
    let dull = card.replace("activeFocusOnTab: true", "");
    engine.register_embedded("Test.Native", "Dull", "qrc:/Dull.qml", Box::leak(dull.into_boxed_str()));
    engine.register_embedded("Test.Native", "Big", "qrc:/Big.qml", Box::leak(big.into_boxed_str()));
}

#[derive(QmlView)]
#[qml(instant)]
pub(super) struct Feed {
    #[qml(local)]
    rows: Option<QmlRows>,
    #[qml(local)]
    extra: Option<(QmlLazy, bool)>,
}

impl Feed {
    fn render(&self, _: &mut Cx<Self>) -> El {
        let list = rune::col().key("feed").w_full().h_full().scroll(rune::ScrollSpec { stick_bottom: false });
        let extra = self.extra.iter().filter(|(_, is_shown)| *is_shown).map(|(extra, _)| extra.element().w_full());
        list.children(extra).children(self.rows.as_ref().map(|rows| rows.element().gap(4.)))
    }
}

struct Page {
    engine: Engine,
    scene: Scene,
    root: Obj,
    feed: Obj,
    rows: QmlRows,
}

impl Page {
    fn new(off: &Offscreen, file: &str, keys: impl IntoIterator<Item = usize>) -> Self {
        let (engine, scene, root) = scene(
            off,
            r#"
            import QtQuick
            import Test.Native
            Rectangle {
                width: 40; height: 100; color: "black"
                property alias feed: feed
                property alias before: before
                Item { id: before; activeFocusOnTab: true }
                Feed { id: feed; width: 40; height: 100 }
            }
        "#,
        );
        scene.set_size(Size::new(40., 100.));
        let feed = root.get_named("feed").unwrap().as_object().unwrap().clone();
        let rows = Mount::<Feed>::rows(&feed, file, "name", &[]).unwrap();
        let shown = rows.clone();
        let page = Self { engine, scene, root, feed, rows };
        Mount::<Feed>::update(&page.feed, |s, _| s.rows = Some(shown));
        page.set(keys);
        page
    }

    fn before(&self) -> Obj {
        self.root.get_named("before").unwrap().as_object().unwrap().clone()
    }

    fn set(&self, keys: impl IntoIterator<Item = usize>) {
        self.rows.set(keys.into_iter().map(|key| key.to_string())).unwrap();
        Mount::<Feed>::update(&self.feed, |_, tx| tx.instant());
        self.frame();
    }

    fn frame(&self) {
        self.scene.frame(Instant::now());
        self.engine.poll();
        assert!(!Mount::<Feed>::of(&self.feed).failed.get());
    }

    fn scroll_to(&self, y: f64) {
        Mount::<Feed>::update(&self.feed, |_, tx| {
            tx.live_only();
            tx.scroll_to_instant_f64("feed", 0., y);
        });
        self.frame();
    }

    fn made(&self) -> Vec<usize> {
        (0..CARDS * 2).filter(|key| self.rows.object(&key.to_string()).is_some()).collect()
    }

    fn births(&self) -> u32 {
        Mount::<Feed>::of(&self.feed).parts.made()
    }

    fn top(&self, key: usize) -> f64 {
        let card = self.rows.object(&key.to_string()).unwrap();
        item::to_scene(&card).map_rect(item::local_rect(&card)).y
    }

    /// The cards in view follow each other without a hole and fill it.
    fn is_filled(&self) -> bool {
        let mut at = f64::INFINITY;
        for i in 0..self.rows.len() {
            let Some(card) = self.rows.object(&self.rows.key(i).unwrap()) else { continue };
            if Mount::<Feed>::of(&self.feed).is_out_of_view(&card) {
                continue;
            }
            let r = item::to_scene(&card).map_rect(item::local_rect(&card));
            if at == f64::INFINITY && r.y > 4. || at != f64::INFINITY && (r.y - at - 4.).abs() > 0.01 {
                return false;
            }
            at = r.bottom();
        }
        at != f64::INFINITY && at >= 96.
    }

    fn close(self) {
        self.root.destroy();
        self.engine.shut_down();
    }
}

#[test]
fn only_rows_near_the_view_are_made() {
    let off = Offscreen::default();
    let page = Page::new(&off, "qrc:/Card.qml", 0..CARDS);
    assert!(page.is_filled());
    let first = page.made();
    assert!(first.starts_with(&[0, 1, 2]) && first.len() < 10, "{first:?}");
    let gone = page.rows.object("0").unwrap();
    assert_eq!((page.rows.height_of("2"), page.rows.height_of("49")), (40., page.rows.usual_height()));
    for y in (0..1600).step_by(35) {
        page.scroll_to(f64::from(y));
        assert!(page.is_filled(), "at {y}: {:?}", page.made());
        assert!(page.made().len() < 12, "at {y}: {:?}", page.made());
    }
    assert!(gone.is_ending());
    assert_eq!((page.rows.height_of("0"), page.rows.height_of("2")), (20., 40.));
    page.close();
}

#[test]
fn no_row_is_made_in_vain() {
    let off = Offscreen::default();
    let page = Page::new(&off, "qrc:/Big.qml", 0..CARDS);
    assert_eq!(page.made(), [0, 1]);
    assert_eq!(page.births(), 2);
    let above = Page::new(&off, "qrc:/Big.qml", 0..CARDS);
    Mount::<Feed>::reveal(&above.feed, &above.rows, "30").unwrap();
    above.frame();
    assert!(above.is_filled() && above.made().len() < 5, "{:?}", above.made());
    assert!(above.births() < 7, "{}", above.births());
    page.close();
    above.close();
}

#[test]
fn rows_added_or_removed_above_leave_the_view_alone() {
    let off = Offscreen::default();
    let page = Page::new(&off, "qrc:/Card.qml", 10..CARDS);
    page.scroll_to(400.);
    let seen = *page.made().iter().find(|key| page.top(**key) >= 0.).unwrap();
    let (card, top) = (page.rows.object(&seen.to_string()).unwrap(), page.top(seen));
    page.set(0..CARDS);
    assert_eq!((page.rows.object(&seen.to_string()).unwrap(), page.top(seen)), (card.clone(), top));
    page.set(14..CARDS);
    assert_eq!((page.rows.object(&seen.to_string()).unwrap(), page.top(seen)), (card, top));
    assert!(page.is_filled());
    assert!(page.rows.set(["1", "1"]).is_err());
    page.close();
}

#[test]
fn tab_goes_on_to_rows_not_made_yet() {
    let off = Offscreen::default();
    let page = Page::new(&off, "qrc:/Card.qml", 0..CARDS);
    focus::force(&page.rows.object("0").unwrap(), focus::OTHER);
    let there = (1..CARDS).map(|key| (key, false));
    let back = (0..CARDS - 1).rev().map(|key| (key, true));
    for (key, is_back) in there.chain(back) {
        assert!(page.scene.input(&tab(is_back)));
        let card = page.rows.object(&key.to_string()).unwrap();
        assert_eq!(page.scene.focus_item(), Some(card), "{key}, back: {is_back}");
        page.frame();
        let top = page.top(key);
        assert!((0. ..100.).contains(&top), "{key}, back: {is_back}, at {top}");
    }
    page.close();
}

#[test]
fn tab_enters_at_the_first_and_the_last_row() {
    let off = Offscreen::default();
    let page = Page::new(&off, "qrc:/Card.qml", 0..CARDS);
    for (at, is_back, key) in [(600., false, 0), (0., true, CARDS - 1), (600., true, CARDS - 1), (0., false, 0)] {
        focus::force(&page.before(), focus::OTHER);
        page.scroll_to(at);
        assert!(page.scene.input(&tab(is_back)));
        page.frame();
        assert_eq!(page.scene.focus_item(), page.rows.object(&key.to_string()), "from {at}, back: {is_back}");
        assert!((0. ..100.).contains(&page.top(key)), "from {at}, back: {is_back}");
    }
    page.close();
}

#[test]
fn tab_passes_a_list_without_anything_to_focus() {
    let off = Offscreen::default();
    let page = Page::new(&off, "qrc:/Dull.qml", 0..CARDS);
    focus::force(&page.before(), focus::OTHER);
    page.scroll_to(600.);
    for is_back in [false, true] {
        page.scene.input(&tab(is_back));
        assert_eq!(page.scene.focus_item(), Some(page.before()));
    }
    page.close();
}

#[test]
fn a_row_with_the_focus_outlives_scrolling() {
    let off = Offscreen::default();
    let page = Page::new(&off, "qrc:/Card.qml", 0..CARDS);
    let first = page.rows.object("1").unwrap();
    focus::force(&first, focus::OTHER);
    page.scroll_to(1200.);
    assert!(page.made().starts_with(&[1]) && !page.made().contains(&2));
    assert_eq!(page.scene.focus_item(), Some(first));
    assert!(page.scene.input(&tab(false)));
    page.frame();
    let at = page.scene.focus_item().unwrap().get_named("name").unwrap().text().to_string();
    assert_eq!(at, "2", "{:?}", page.made());
    assert!((0. ..100.).contains(&page.top(2)));
    page.close();
}

#[test]
fn a_far_row_is_made_to_be_revealed() {
    let off = Offscreen::default();
    let page = Page::new(&off, "qrc:/Card.qml", 0..CARDS);
    let card = Mount::<Feed>::reveal(&page.feed, &page.rows, "43").unwrap();
    page.frame();
    assert_eq!(page.rows.object("43"), Some(card));
    let (top, height) = (page.top(43), page.rows.object("43").unwrap().num(item::item::HEIGHT));
    assert!(top >= 0. && top + height <= 100., "{top} {height}");
    assert!(page.is_filled());
    assert_eq!(Mount::<Feed>::reveal(&page.feed, &page.rows, "77"), None);
    page.close();
}

#[test]
fn a_row_that_grows_moves_those_below() {
    let off = Offscreen::default();
    let page = Page::new(&off, "qrc:/Card.qml", 0..CARDS);
    let before = page.top(1);
    let card = page.rows.object("0").unwrap();
    card.set(card.ty().slot(dux_engine::Atom::new("isOpen")).unwrap(), true);
    for _ in 0..3 {
        page.frame();
    }
    assert_eq!(page.top(1), before + 40.);
    page.close();
}

#[test]
fn rows_that_cannot_be_made_take_no_room() {
    let off = Offscreen::default();
    let page = Page::new(&off, "qrc:/Tile.qml", 0..3);
    assert!(page.made().is_empty());
    page.close();
}

#[test]
fn a_lazy_piece_is_made_once_when_first_shown() {
    let off = Offscreen::default();
    let page = Page::new(&off, "qrc:/Card.qml", 0..3);
    let extra = Mount::<Feed>::lazy_component(&page.feed, "extra", "qrc:/Card.qml", &[("name", Value::str("1"))]);
    let show = |is_shown| {
        Mount::<Feed>::update(&page.feed, |s, _| s.extra = Some((extra.clone(), is_shown)));
        page.frame();
        extra.object()
    };
    assert_eq!(show(false), None);
    let made = show(true).unwrap();
    assert_eq!((made.num(item::item::HEIGHT), page.top(0)), (30., 30.));
    assert_eq!(show(false), Some(made.clone()));
    assert_eq!((show(true), page.top(0)), (Some(made), 30.));
    page.close();
}

#[test]
fn a_list_as_high_as_its_rows_has_them_all() {
    let off = Offscreen::default();
    let (engine, scene, root) = scene(
        &off,
        r#"
        import QtQuick
        import Test.Native
        Item {
            width: 40; height: 100
            property alias feed: feed
            Feed { id: feed; width: 40 }
        }
    "#,
    );
    let feed = root.get_named("feed").unwrap().as_object().unwrap().clone();
    let rows = Mount::<Feed>::rows(&feed, "qrc:/Card.qml", "name", &[]).unwrap();
    rows.set((0..12).map(|key| key.to_string())).unwrap();
    let shown = rows.clone();
    Mount::<Feed>::update(&feed, |s, _| s.rows = Some(shown));
    scene.frame(Instant::now());
    let heights: Vec<_> =
        (0..12).filter_map(|key| rows.object(&key.to_string())).map(|row| row.num(item::item::HEIGHT)).collect();
    assert_eq!(heights.len(), 12);
    assert_eq!(feed.num(item::item::HEIGHT), heights.iter().sum::<f64>() + 11. * 4.);
    root.destroy();
    engine.shut_down();
}

use super::*;

const TRIP: f64 = 0.1;

pub(super) fn register(engine: &Engine) {
    Slider::register(engine, "Test.Native");
    Track::register(engine, "Test.Native");
}

#[derive(QmlView)]
#[qml(instant, tick, method fn slide(), signal fn rested())]
struct Slider {
    #[qml(local)]
    left_at: Option<f64>,
    #[qml(local)]
    at: f32,
    #[qml(events)]
    events: Events,
}

impl Slider {
    fn slide(o: &Obj) {
        Mount::<Self>::update(o, |s, tx| {
            s.left_at = Some(tx.clock());
            tx.wake_after(Duration::ZERO);
        });
    }

    fn tick(&mut self, tx: &mut rune::Tx) -> bool {
        let Some(left_at) = self.left_at else { return false };
        let share = ((tx.clock() - left_at) / TRIP).min(1.);
        self.at = share as f32 * 20.;
        if share < 1. {
            tx.wake_after(Duration::ZERO);
            return true;
        }
        self.left_at = None;
        self.rested();
        true
    }

    fn render(&self, _: &mut Cx<Self>) -> El {
        el().w_full().h_full().child(el().absolute(self.at, 0.).size(10., 10.).fill(Color::WHITE))
    }
}

#[test]
fn a_view_moves_by_its_own_clock_and_comes_to_rest() {
    let off = Offscreen::default();
    let source = r#"
        import QtQuick
        import Test.Native
        Rectangle {
            width: 40; height: 10; color: "black"
            property int rests: 0
            Slider { anchors.fill: parent; onRested: parent.rests++; Component.onCompleted: slide() }
        }
    "#;
    let (_engine, scene, root) = scene(&off, source);
    let start = Instant::now();
    let after = |ms| scene.frame(start + Duration::from_millis(ms));
    let rests = || root.get_named("rests").unwrap().number();
    let lit = |ms, x| pixel(&off.render(&after(ms).unwrap(), 1.).unwrap(), x, 5) == [255; 4];
    assert!(lit(0, 2));
    after(20);
    after(40);
    assert!(lit(60, 14) && !lit(60, 9));
    assert_eq!(rests(), 0.);
    after(80);
    after(100);
    assert!(lit(116, 25));
    assert_eq!(rests(), 1.);
    after(133);
    assert!(after(150).is_none());
    assert_eq!(rests(), 1.);
}

#[derive(QmlView)]
#[qml(instant, tick, method fn put(at: f64, renders: bool))]
struct Track {
    #[qml(local)]
    wanted: f32,
    #[qml(local)]
    at: Place,
    #[qml(local)]
    renders: Cell<u32>,
    #[qml(local)]
    slot: Option<QmlElement>,
}

struct Place(rune::Live<[f32; 2]>);

impl Default for Place {
    fn default() -> Self {
        Self(rune::Live::new([0.; 2]))
    }
}

impl Track {
    fn put(o: &Obj, at: f64, renders: bool) {
        Mount::<Self>::update(o, |s, tx| {
            s.wanted = at as f32;
            if !renders {
                tx.live_only();
            }
        });
    }

    fn tick(&mut self, _: &mut rune::Tx) -> bool {
        self.at.0.set([self.wanted, 0.]);
        false
    }

    fn render(&self, _: &mut Cx<Self>) -> El {
        self.renders.set(self.renders.get() + 1);
        let slot = self.slot.as_ref().map(|slot| slot.element().absolute(0., 0.).size(10., 10.));
        let native = slot.is_none().then(|| el().absolute(0., 0.).size(10., 10.).fill(Color::srgb(0x0000ff)));
        el().w_full()
            .h_full()
            .child(el().absolute(0., 0.).size(40., 10.).live_offset(&self.at.0).children(slot).children(native))
    }
}

#[test]
fn a_live_value_moves_a_view_that_is_not_rendered_again() {
    moves_by_a_live_value(false);
    moves_by_a_live_value(true);
}

fn moves_by_a_live_value(has_slot: bool) {
    let off = Offscreen::default();
    let source = r#"
        import QtQuick
        import Test.Native
        Rectangle {
            width: 40; height: 10; color: "black"
            property alias track: track
            Track { id: track; anchors.fill: parent }
        }
    "#;
    let (engine, scene, root) = scene(&off, source);
    let track = root.get_named("track").unwrap().as_object().unwrap().clone();
    if has_slot {
        let inputs = [("count", Value::Number(6.))];
        let slot = Mount::<Track>::component(&track, "slot", "qrc:/Tile.qml", &inputs).unwrap();
        Mount::<Track>::update(&track, |s, _| s.slot = Some(slot));
    }
    let renders = || Mount::<Track>::inspect(&track, |s| s.renders.get()).unwrap();
    scene.frame(Instant::now()).unwrap();
    let before = renders();
    for (at, renders) in [(20., false), (5., false), (12., true), (25., true)] {
        engine.invoke(&track, "put", &[Value::Number(at), Value::Bool(renders)]).unwrap().unwrap();
        let p = off.render(&scene.frame(Instant::now()).unwrap(), 1.).unwrap();
        assert_eq!(pixel(&p, at as u32 + 5, 5), [0, 0, 255, 255], "{at}, slot: {has_slot}, renders: {renders}");
        assert_eq!(pixel(&p, at as u32 + 12, 5), [0, 0, 0, 255], "{at}, slot: {has_slot}, renders: {renders}");
    }
    assert_eq!(renders(), before + 2);
    root.destroy();
    engine.shut_down();
}

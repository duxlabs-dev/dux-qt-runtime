use super::*;

thread_local!(static VIEWS: Cell<usize> = const { Cell::new(0) });

const LIST: &str = "list";

thread_local!(static PICTURE: rune::Pixels = {
    let texel = |at: u32| [(at * 3) as u8, 200, (at * 7) as u8, 255];
    rune::Pixels::from_rgba(9, 9, (0..81).flat_map(texel).collect::<Vec<_>>())
});

#[derive(QmlView)]
#[qml(instant, method fn scroll_to(y: f64))]
pub(super) struct Roster {
    first: i32,
    count: i32,
    fade: f32,
    blur: f32,
    clear: f32,
    pressable: bool,
}

impl Roster {
    fn scroll_to(o: &Obj, y: f64) {
        Mount::<Self>::update(o, |_, tx| {
            tx.live_only();
            tx.scroll_to_instant_f64(LIST, 0., y);
        });
    }

    fn row(&self, index: usize) -> El {
        let number = self.first + index as i32;
        let tint = [Color::BLACK, color(super::super::Color::from_u8(90, 20, 20, 255))][number as usize % 2];
        let label = rune::text(format!("Row {number}")).font(rune::TextStyle::new(10., 400.)).color(Color::WHITE);
        let picture = PICTURE.with(|p| el().size(9., 9.).radius(2.).pixels(p));
        let row = row().w_full().h(17.).instant_changes().items_center().px(4.).radius(3.).fill(tint);
        let row = row.child(picture).child(label);
        if !self.pressable {
            return row;
        }
        row.hit().on_press(|_: &mut Self| {}).press_scale_inset(8., 2.).clip_corners([3.; 4])
    }

    fn render(&self, _: &mut Cx<Self>) -> El {
        VIEWS.set(VIEWS.get() + 1);
        let rows = rune::col().w_full().instant_changes().growth(rune::GrowthSpec::default()).virtual_rows(
            self.count.max(0) as usize,
            17.,
            |s: &Self, index| (s.first + index as i32).to_string().into(),
            Self::row,
        );
        let mut list =
            rune::col().key(LIST).w_full().h(60.).scroll(rune::ScrollSpec { stick_bottom: false }).child(rows);
        if self.fade > 0. {
            let fade = rune::ScrollFade::strength(self.fade).blur(self.blur);
            let fade = if self.clear > 0. { fade.stops(&[(self.clear, 0.)]) } else { fade };
            list = list.scroll_fade(fade);
        }
        let foot = row().w_full().h(20.).child(el().size(9., 9.).fill(Color::WHITE));
        rune::col().w_full().h_full().child(list).child(foot)
    }
}

const STAGE: &str = r#"
    import QtQuick
    import Test.Native
    Rectangle {
        width: 90; height: 80; color: "blue"
        property alias list: list
        Roster { id: list; property real at: 0; x: 3; width: 80; height: 80; count: 40 }
    }
"#;

struct Stage<'a> {
    off: &'a Offscreen,
    engine: Engine,
    scene: Scene,
    list: Obj,
    scale: f64,
}

impl<'a> Stage<'a> {
    fn new(off: &'a Offscreen, scale: f64) -> Self {
        let (engine, scene, root) = scene(off, STAGE);
        scene.set_size(Size::new(90., 80.));
        scene.set_scale(scale);
        let list = root.get_named("list").unwrap().as_object().unwrap();
        Self { off, engine, scene, list, scale }
    }

    fn set(&self, name: &str, value: impl Into<Value>) {
        self.list.set(self.list.ty().slot(dux_engine::Atom::new(name)).unwrap(), value);
    }

    fn scroll(&self, y: f64) {
        self.engine.invoke(&self.list, "scrollTo", &[y.into()]).unwrap().unwrap();
    }

    fn draw(&self) -> Vec<u8> {
        self.draw_at(Instant::now())
    }

    fn draw_at(&self, now: Instant) -> Vec<u8> {
        let frame = self.scene.frame(now).unwrap();
        self.off.render(&frame, self.scale).unwrap().rgba.to_vec()
    }
}

impl Drop for Stage<'_> {
    fn drop(&mut self) {
        self.engine.shut_down();
    }
}

#[test]
fn a_scrolled_list_looks_as_one_drawn_afresh() {
    let off = Offscreen::default();
    for scale in [1., 1.25, 1.5, 2.] {
        for fade in [0., 12.] {
            let kept = Stage::new(&off, scale);
            kept.set("fade", fade);
            kept.draw();
            for y in 1..5 {
                kept.scroll(f64::from(y));
                kept.draw();
            }
            for (y, first) in [(3., 0), (3.4, 0), (20., 0), (240., 0), (12., 0), (12., 2), (31.7, 2), (0., 2)] {
                kept.set("first", first);
                kept.scroll(y);
                let fresh = Stage::new(&off, scale);
                fresh.set("fade", fade);
                fresh.set("first", first);
                fresh.draw();
                fresh.scroll(y);
                let (a, b) = (kept.draw(), fresh.draw());
                let unlike = a.chunks(4).zip(b.chunks(4)).filter(|(a, b)| a != b).count();
                assert_eq!(unlike, 0, "scale {scale}, fade {fade}, at {y} from {first}");
            }
        }
    }
}

#[test]
fn a_list_after_a_pause_clips_like_a_moving_list() {
    let off = Offscreen::default();
    for scale in [1.25, 1.5] {
        let paused = Stage::new(&off, scale);
        let now = Instant::now();
        paused.draw_at(now);
        paused.scroll(240.);
        paused.draw_at(now + Duration::from_millis(16));
        paused.scroll(12.);
        // After a gap Rune can fold the scroll clip into each row. The
        // origin at x=3 lands between pixels at both of these scales.
        let a = paused.draw_at(now + Duration::from_millis(516));
        let fresh = Stage::new(&off, scale);
        let start = Instant::now();
        fresh.draw_at(start);
        fresh.scroll(12.);
        let b = fresh.draw_at(start + Duration::from_millis(16));
        assert!(a == b, "scale {scale}");
    }
}

#[test]
fn a_scrolled_list_draws_only_the_rows_that_came() {
    let off = Offscreen::default();
    for (fade, least) in [(0., 80), (12., 15)] {
        let stage = Stage::new(&off, 1.);
        stage.set("fade", fade);
        let cost = |y| {
            stage.scroll(y);
            let cost = off.measure(&stage.scene.frame(Instant::now()).unwrap(), 1.).unwrap();
            (cost.drawn, cost.kept)
        };
        let settled: Vec<_> = [1., 2., 3., 4., 5., 6., 7., 8.].map(cost).into();
        let (drawn, kept) = settled[7];
        assert!(kept * 100 > drawn * least, "fade {fade}: {settled:?}");
    }
}

#[test]
fn a_property_only_qml_knows_does_not_ask_the_view() {
    let off = Offscreen::default();
    let stage = Stage::new(&off, 1.);
    stage.draw();
    VIEWS.set(0);
    stage.set("at", 5.);
    stage.draw();
    assert_eq!(VIEWS.get(), 0);
    stage.set("count", 3);
    stage.draw();
    assert_eq!(VIEWS.get(), 1);
}

#[test]
fn a_list_fades_at_its_edges() {
    let off = Offscreen::default();
    let stage = Stage::new(&off, 1.);
    let edge = |fade| {
        stage.set("fade", fade);
        stage.scroll(20.);
        let pixels = stage.draw();
        [1, 20].map(|y| <[u8; 4]>::try_from(&pixels[(y * 90 + 70) * 4..][..4]).unwrap())
    };
    let ([hard, inner], [soft, same]) = (edge(0.), edge(12.));
    assert!(soft[2] > hard[2] + 100, "{hard:?} {soft:?}");
    assert_eq!(inner, same);
}

#[test]
fn a_list_that_blurs_at_its_edges_fades_there() {
    let off = Offscreen::default();
    for scale in [1., 1.5] {
        let drawn = |blur: f64, clear: f64| {
            let stage = Stage::new(&off, scale);
            stage.set("fade", 12.);
            stage.set("blur", blur);
            stage.set("clear", clear);
            stage.draw();
            stage.scroll(20.);
            let p = stage.draw();
            assert!(!Mount::<Roster>::of(&stage.list).failed.get());
            p
        };
        let (plain, blurred, late) = (drawn(0., 0.), drawn(2., 0.), drawn(2., 0.5));
        assert_eq!(plain.chunks(4).zip(blurred.chunks(4)).filter(|(a, b)| a != b).count(), 0);
        let row = (90. * scale) as usize * 4;
        let at = |p: &[u8], y: f64| p[(y * scale) as usize * row + (70. * scale) as usize * 4 + 2];
        assert_eq!(at(&late, 4.), 255);
        assert!(at(&plain, 4.) < 230);
        assert!((100..160).contains(&at(&late, 9.)), "{}", at(&late, 9.));
        assert_eq!(at(&late, 13.), at(&plain, 13.));
    }
}

#[test]
fn a_pressed_row_is_drawn_in() {
    let off = Offscreen::default();
    for (scale, fade, blur) in [(1., 0., 0.), (1., 12., 0.), (1., 12., 2.), (1.5, 12., 2.)] {
        let stage = Stage::new(&off, scale);
        stage.set("fade", fade);
        stage.set("blur", blur);
        stage.set("pressable", true);
        stage.draw();
        stage.scroll(20.);
        let blue = |y: f64| {
            stage.scene.set_scale(scale + 1.);
            stage.scene.frame(Instant::now());
            stage.scene.set_scale(scale);
            stage.draw()[((y * scale) as usize * (90. * scale) as usize + (5. * scale) as usize) * 4 + 2]
        };
        let resting = blue(22.);
        let mut time_ms = 1;
        for y in [22., 5.] {
            let pos = dux_scene::Point::new(40., y);
            let (button, modifiers) = (Button::LEFT, Modifiers::NONE);
            stage.scene.input(&InputEvent::PointerPress { pos, button, modifiers, time_ms });
            for step in 1..40 {
                stage.scene.frame(Instant::now() + Duration::from_millis(step * 16));
            }
            assert_eq!(blue(y), 255, "scale {scale}, fade {fade}, blur {blur}, at {y}");
            assert!(!Mount::<Roster>::of(&stage.list).failed.get());
            stage.scene.input(&InputEvent::PointerRelease { pos, button, modifiers, time_ms: time_ms + 1 });
            time_ms += 1000;
        }
        assert!(resting < 60, "{resting}");
    }
}

use super::*;

class! {
    pub(super) GLASS "Glass": ITEM, mod glass {
        state: |_| Mount::<Glass>::create();
        props { MODE "mode": Ty::Int; }
    }
}

struct Glass {
    slot: QmlElement,
    mode: i32,
}

impl View for Glass {
    fn new(o: &Obj) -> Self {
        let slot = Mount::<Self>::component(o, "tile", "qrc:/Tile.qml", &[("count", Value::Number(7.))]).unwrap();
        Self { slot, mode: o.num(glass::MODE) as i32 }
    }

    fn view(&self, _: &mut Cx<Self>) -> El {
        let slot = self.slot.element().absolute(18., 6.);
        let block = el().size(24., 12.).fill(Color::WHITE).absolute(18., 10.);
        let child = match self.mode {
            1 => slot.rotate(std::f32::consts::FRAC_PI_2).opacity(0.5).scale(0.75),
            2 => slot.blur(3.),
            3 => block.rotate(std::f32::consts::FRAC_PI_2).opacity(0.5).scale(0.75),
            4 => block.backdrop_blur(3.),
            5 => block.effect(27),
            6 => row().child(self.slot.element()).child(self.slot.element().key("again")),
            7 => block.rotate(std::f32::consts::FRAC_PI_2).child(el().size(8., 8.).fill(Color::BLACK)),
            8 | 9 => {
                let corners = if self.mode == 8 { [12.; 4] } else { [12., 0., 0., 12.] };
                let whole = || el().size(24., 24.).absolute(0., 0.);
                let grown = whole().fill(Color::WHITE).scale(1.5).opacity(0.5).child(whole().fill(Color::WHITE));
                el().size(24., 24.).absolute(18., 4.).clip_corners(corners).child(grown)
            }
            10 => {
                let around = el().size(24., 12.).absolute(18., 10.).clip_rounded(0.);
                around.rotate(std::f32::consts::FRAC_PI_2).child(self.slot.element().size(24., 12.))
            }
            _ => slot,
        };
        el().size(60., 32.).child(child)
    }
}

#[test]
fn slot_motion_and_blur() {
    let off = Offscreen::default();
    let (engine, scene, root) = scene(
        &off,
        r#"
        import QtQuick
        import Test.Native
        Rectangle { width: 60; height: 32; color: "black"
            Glass { width: 60; height: 32 }
        }
    "#,
    );
    let host = &item::children(&root)[0];
    let now = Instant::now();
    let mut time = now;
    let mut frame = scene.frame(time).unwrap();
    let mut show = |mode| {
        assert!(Mount::<Glass>::update(host, |s, tx| {
            s.mode = mode;
            tx.instant()
        }));
        time += Duration::from_millis(16);
        frame = scene.frame(time).unwrap();
        off.render(&frame, 1.).unwrap()
    };
    let p = show(1);
    assert!(matches!(pixel(&p, 30, 8), [126..=129, 0, 0, 255]), "{:?}", pixel(&p, 30, 8));
    assert_eq!(pixel(&p, 39, 16), [0, 0, 0, 255]);
    let tile = Mount::<Glass>::of(host).tree.borrow().as_ref().unwrap().state().slot.object().clone();
    assert_eq!(item::local_rect(&tile).w, 24.);
    let p = show(2);
    assert!((1..=120).contains(&pixel(&p, 17, 14)[0]), "{:?}", pixel(&p, 17, 14));
    assert!(pixel(&p, 30, 14)[0] > 230);
    let p = show(0);
    assert_eq!(pixel(&p, 17, 14), [0, 0, 0, 255]);
    assert_eq!(pixel(&p, 19, 14), [255, 0, 0, 255]);
    let p = show(3);
    assert!(matches!(pixel(&p, 30, 9), [126..=129, 126..=129, 126..=129, 255]));
    assert_eq!(pixel(&p, 38, 16), [0, 0, 0, 255]);
    let p = show(7);
    assert_eq!(pixel(&p, 30, 23), [255; 4]);
    assert_eq!(pixel(&p, 38, 16), [0, 0, 0, 255]);
    for (mode, is_right_cut) in [(8, true), (9, false)] {
        let p = show(mode);
        assert!(matches!(pixel(&p, 30, 16), [126..=129, 126..=129, 126..=129, 255]), "{:?}", pixel(&p, 30, 16));
        assert_eq!([pixel(&p, 19, 5), pixel(&p, 19, 26), pixel(&p, 16, 16)], [[0, 0, 0, 255]; 3]);
        assert_eq!(pixel(&p, 40, 5) == [0, 0, 0, 255], is_right_cut);
    }
    root.destroy();
    engine.shut_down();
}

#[test]
fn a_turned_slot_is_whole_in_what_holds_it() {
    for (mode, scale) in [(1, 1.1), (10, 1.), (10, 1.1)] {
        let off = Offscreen::default();
        let (engine, scene, root) = scene(
            &off,
            r#"
            import QtQuick
            import Test.Native
            Rectangle { width: 60; height: 32; color: "black"; Glass { width: 60; height: 32 } }
        "#,
        );
        engine.on_warning(|e| panic!("{e}"));
        scene.set_scale(scale);
        scene.frame(Instant::now());
        let host = &item::children(&root)[0];
        assert!(Mount::<Glass>::update(host, |s, tx| {
            s.mode = mode;
            tx.instant()
        }));
        let p = off.render(&scene.frame(Instant::now()).unwrap(), scale).unwrap();
        let red = |x: f64, y: f64| pixel(&p, (x * scale) as u32, (y * scale) as u32)[0];
        let (top, side) = if mode == 1 { (8., 39.) } else { (6., 21.) };
        assert!(red(30., top) > 120, "{mode} {scale}: {}", red(30., top));
        assert_eq!(red(side, 16.), 0, "{mode} {scale}");
        root.destroy();
        engine.shut_down();
    }
}

#[test]
fn reject_unsupported_paint_at_source() {
    let off = Offscreen::default();
    let (engine, scene, root) = scene(
        &off,
        r#"import QtQuick
        import Test.Native
        Rectangle { width:60; height:32; color:"blue"
            Glass { mode:4; width:60; height:32 }
            Glass { mode:5; width:60; height:32 }
            Glass { mode:6; width:60; height:32 }
        }"#,
    );
    let log = Rc::new(RefCell::new(Vec::new()));
    let errors = log.clone();
    engine.on_warning(move |e| errors.borrow_mut().push(e.to_string()));
    let p = off.render(&scene.frame(Instant::now()).unwrap(), 1.).unwrap();
    assert_eq!(pixel(&p, 30, 16), [0, 0, 255, 255]);
    let errors = log.borrow();
    for (line, reason) in [(4, "backdrop blur"), (5, "effect 27"), (6, "duplicate QML slot")] {
        assert!(errors.iter().any(|e| e.contains(&format!("Main.qml:{line}:")) && e.contains(reason)), "{errors:?}");
    }
    root.destroy();
    engine.shut_down();
}

#[test]
fn quick_effect_and_backdrop() {
    let off = Offscreen::default();
    let (engine, scene, root) = scene(
        &off,
        r#"
        import QtQuick
        import QtQuick.Effects
        import Test.Native
        Rectangle {
            width:60; height:32; color:"black"
            Item {
                id: behind; width:60; height:16
                Pill { width:24; height:12; lit:true }
            }
            MultiEffect { width:60; height:16; source:behind; blurEnabled:true; blur:1; blurMax:10; autoPaddingEnabled:false }
            Pill { y:18; width:24; height:12
                layer.enabled:true
                layer.effect: MultiEffect { brightness:1 }
            }
        }
    "#,
    );
    let p = off.render(&scene.frame(Instant::now()).unwrap(), 1.).unwrap();
    assert!(matches!(pixel(&p, 25, 6), [1..=119, _, _, 255]), "{:?}", pixel(&p, 25, 6));
    assert_eq!(pixel(&p, 10, 24), [255; 4]);
    root.destroy();
    engine.shut_down();
}

#[test]
fn popup_motion_on_either_side() {
    let off = Offscreen::default();
    for native in [true, false] {
        let qml = if native {
            r#"import QtQuick
            import Test.Native
            Rectangle { width:60; height:32; color:"black"
                Glass { width:60; height:32 }
            }"#
        } else {
            r#"import QtQuick
            import Test.Native
            Rectangle { width:60; height:32; color:"black"
                Pill { x:18; y:10; width:24; height:12; lit:true
                    NumberAnimation on scale { from:1; to:0.75; duration:160 }
                    NumberAnimation on opacity { from:1; to:0.5; duration:160 }
                    NumberAnimation on rotation { from:0; to:90; duration:160 }
                }
            }"#
        };
        let (engine, scene, root) = scene(&off, qml);
        let host = &item::children(&root)[0];
        let now = Instant::now();
        let mut frame = scene.frame(now).unwrap();
        if native {
            assert!(Mount::<Glass>::update(host, |s, _| s.mode = 1));
        }
        let mut mid = false;
        for i in 1..=120 {
            let Some(next) = scene.frame(now + Duration::from_millis(i * 16)) else { continue };
            frame = next;
            if !mid {
                let p = off.render(&frame, 1.).unwrap();
                mid = (138..=242).contains(&pixel(&p, 30, 16)[0]);
            }
        }
        assert!(mid, "no intermediate frame, native={native}");
        let p = off.render(&frame, 1.).unwrap();
        assert!((126..=129).contains(&pixel(&p, 30, 8)[0]), "native={native} {:?}", pixel(&p, 30, 8));
        assert_eq!(pixel(&p, 40, 16), [0, 0, 0, 255]);
        assert!(!clock::active(&engine));
        root.destroy();
        engine.shut_down();
    }
}

#[derive(QmlView)]
#[qml(instant)]
pub(super) struct Overhang {
    wide: bool,
}

impl Overhang {
    fn render(&self, _: &mut Cx<Self>) -> El {
        let reach = if self.wide { 12. } else { 6. };
        el().size(12., 8.).child(el().absolute(-reach / 2., 2.).size(reach, 4.).fill(Color::WHITE))
    }
}

#[test]
fn a_piece_draws_past_its_edges_as_an_item_does() {
    let off = Offscreen::default();
    let (engine, scene, root) = scene(
        &off,
        r#"
        import QtQuick
        import Test.Native
        Rectangle {
            width: 60; height: 32; color: "black"
            Overhang { x: 10; y: 4; width: 12; height: 8 }
            Overhang { x: 30; y: 12; width: 12; height: 8; rotation: 90 }
            Item {
                x: 46; y: 4; width: 12; height: 8; clip: true
                Overhang { width: 12; height: 8 }
            }
        }
    "#,
    );
    scene.set_scale(1.5);
    let before = scene.frame(Instant::now()).unwrap();
    let p = off.render(&before, 1.5).unwrap();
    let lit = |x: f64, y: f64| pixel(&p, (x * 1.5) as u32, (y * 1.5) as u32)[0] > 250;
    assert!(lit(8., 8.) && lit(12., 8.) && !lit(6., 8.));
    assert!(lit(36., 8.) && lit(36., 11.) && !lit(36., 5.));
    assert!(lit(47., 8.) && !lit(44., 8.));
    let wide = item::children(&root)[0].clone();
    wide.set(wide.ty().slot(dux_engine::Atom::new("wide")).unwrap(), true);
    let after = scene.frame(Instant::now()).unwrap();
    let p = off.render(&after, 1.5).unwrap();
    assert!(pixel(&p, 7, 12)[0] > 250);
    root.destroy();
    engine.shut_down();
}

// Ported from dux-qt-runtime (LGPL-3.0-only).
use super::*;
use dux_scene::{Insets, LayerSpec, Size};
use window::{WINDOW, handle, window as base};

pub fn register(e: &Engine) {
    // Its one type is the panel of an X11 desktop. Plugins import it beside what works everywhere.
    e.register("Quickshell.X11", &[], &[]);
    e.register("Quickshell", &[], &[("PanelWindow", &PANEL), ("ExclusionMode", &MODE)]);
    if cfg!(target_os = "linux") {
        e.register(
            "Quickshell.Wayland",
            &[],
            &[("WlrLayershell", &SHELL), ("WlrLayer", &LAYER), ("WlrKeyboardFocus", &KEYBOARD)],
        );
    }
}
class! {
    MODE "ExclusionMode", mod mode {
        kind: Kind::Abstract("enum");
        enums {
            "Enum" { Normal = 0, Ignore = 1, Auto = 2 }
        }
    }
}
class! {
    LAYER "WlrLayer", mod layer {
        kind: Kind::Abstract("enum");
        enums {
            "Enum" { Background = 0, Bottom = 1, Top = 2, Overlay = 3 }
        }
    }
}
class! {
    KEYBOARD "WlrKeyboardFocus", mod keyboard {
        kind: Kind::Abstract("enum");
        enums {
            "Enum" { None = 0, Exclusive = 1, OnDemand = 2 }
        }
    }
}
class! {
    SHELL "WlrLayershell", mod shell {
        qt: "qs::wayland::layershell::WlrLayershell";
        kind: Kind::Abstract("attached to PanelWindow");
        attached: ATTACHED;
        enums {
            "Layer" { Background = 0, Bottom = 1, Top = 2, Overlay = 3 }
            // Of WlrKeyboardFocus.
            "Focus" { None = 0, Exclusive = 1, OnDemand = 2 }
        }
    }
}
class! {
    pub(super) ATTACHED "WlrLayershellAttached", mod attached {
        qt: "qs::wayland::layershell::WlrLayershell";
        state: |_| Rc::new(Options);
        props {
            LAYER "layer": Ty::Int => Def::Num(2.);
            NAMESPACE "namespace": Ty::String => Def::Str("quickshell");
            KEYBOARD "keyboardFocus": Ty::Int;
            FOCUS "focusOnMap": Ty::Bool => Def::Bool(true);
            ANCHORS "anchors": Ty::Group(&super::panel::ANCHORS), flag::ALIAS;
            ZONE "exclusiveZone": Ty::Int, flag::ALIAS;
            MODE "exclusionMode": Ty::Int, flag::ALIAS;
            MARGINS "margins": Ty::Group(&geometry::MARGINS), flag::ALIAS;
            ABOVE "aboveWindows": Ty::Bool, flag::ALIAS;
            FOCUSABLE "focusable": Ty::Bool, flag::ALIAS;
        }
        methods {
            "releaseKeyboardFocus" => |a, _| {
                if let Some(o) = a.parent().filter(|p| p.is_class(&PANEL)) {
                    withdraw(&o)
                }
                Ok(Value::Undefined)
            };
        }
    }
}
class! {
    pub(super) ANCHORS "PanelAnchors", mod anchors {
        props {
            LEFT "left": Ty::Bool;
            RIGHT "right": Ty::Bool;
            TOP "top": Ty::Bool;
            BOTTOM "bottom": Ty::Bool;
        }
    }
}
class! {
    pub(super) PANEL "PanelWindow": WINDOW, mod panel {
        qt: "qs::wayland::layershell::WaylandPanelInterface";
        kind: if cfg!(target_os = "linux") { Kind::Creatable } else { Kind::Abstract("No PanelWindow backend loaded.") };
        state: |_| Rc::new(Panel::default());
        props {
            ANCHORS "anchors": Ty::Group(&ANCHORS);
            MARGINS "margins": Ty::Group(&geometry::MARGINS);
            ZONE "exclusiveZone": Ty::Int;
            MODE "exclusionMode": Ty::Int => Def::Num(2.);
            ABOVE "aboveWindows": Ty::Bool => Def::Bool(true);
            FOCUSABLE "focusable": Ty::Bool;
        }
    }
}
// Only for the reload popup, on Windows. There a config that asks for a panel is told that there is none.
class! {
    pub(super) AT_EDGE "PanelWindow": PANEL, mod at_edge {
        state: |_| Rc::new(Panel::default());
    }
}
#[derive(Default)]
struct Panel {
    syncing: Cell<bool>,
    releasing: Cell<bool>,
}
impl Native for Panel {
    fn ignores_declared(&self) -> bool {
        true
    }

    fn begin(&self, o: &Obj) {
        // WlrLayershell and PanelWindow expose the same layer surface.
        let opts = o.attached(&ATTACHED);
        for (alias, slot) in [
            (attached::ANCHORS, panel::ANCHORS),
            (attached::MARGINS, panel::MARGINS),
            (attached::ZONE, panel::ZONE),
            (attached::MODE, panel::MODE),
            (attached::ABOVE, panel::ABOVE),
            (attached::FOCUSABLE, panel::FOCUSABLE),
        ] {
            opts.set_alias(alias, dux_engine::object::Alias { obj: o.downgrade(), slot: Some(slot), field: None });
        }
        for slot in [panel::ANCHORS, panel::MARGINS] {
            let group = o.group(slot).unwrap();
            for s in 0..4 {
                let weak = o.downgrade();
                group.on(dux_engine::SigId::changed(s), move |_, _| {
                    if let Some(o) = weak.upgrade() {
                        apply(&o)
                    }
                });
            }
        }
    }
    fn filter(&self, o: &Obj, slot: Slot, value: Value) -> Option<Value> {
        // An explicit zone selects Normal even when writing the default zero.
        // For a changed zone, switch mode after storing it so observers see both.
        if slot == panel::ZONE && value.as_number() == Some(o.stored_num(slot)) {
            o.set(panel::MODE, 0);
        }
        Some(value)
    }
    fn complete(&self, o: &Obj) {
        window::finish_panel(o)
    }
    fn changed(&self, o: &Obj, s: Slot, _: &Value) {
        match s {
            panel::ZONE => o.set(panel::MODE, 0),
            panel::ABOVE if !self.syncing.get() => {
                o.attached(&ATTACHED).set(attached::LAYER, if o.flag(s) { 2 } else { 1 })
            }
            panel::FOCUSABLE if !self.syncing.get() => {
                o.attached(&ATTACHED).set(attached::KEYBOARD, if o.flag(s) { 2 } else { 0 })
            }
            base::IMPLICIT_WIDTH | base::IMPLICIT_HEIGHT | panel::MODE => (),
            _ => return,
        }
        apply(o)
    }
}
struct Options;
impl Native for Options {
    fn changed(&self, a: &Obj, s: Slot, _: &Value) {
        let Some(o) = a.parent().filter(|p| p.is_class(&PANEL)) else { return };
        let panel = o.state::<Panel>().unwrap();
        let old = panel.syncing.replace(true);
        match s {
            attached::LAYER => o.set(panel::ABOVE, a.num(s) > 1.),
            attached::KEYBOARD => o.set(panel::FOCUSABLE, a.num(s) != 0.),
            _ => (),
        }
        panel.syncing.set(old);
        apply(&o)
    }
}
/// The compositor sizes a side between two anchors, and may go on with a side that it once gave another size than asked.
pub(super) fn implicit_changed(o: &Obj, s: Slot, old: f64) {
    let Some(w) = handle(o) else { return };
    let implicit = |s| o.num(s).max(1.);
    w.set_size(Size::new(implicit(base::IMPLICIT_WIDTH), implicit(base::IMPLICIT_HEIGHT)));
    let (side, ends) = match s {
        base::IMPLICIT_WIDTH => (base::WIDTH, [anchors::LEFT, anchors::RIGHT]),
        _ => (base::HEIGHT, [anchors::TOP, anchors::BOTTOM]),
    };
    let anchors = o.group(panel::ANCHORS).unwrap();
    let spans = ends.iter().all(|end| anchors.flag(*end));
    if !spans && o.num(side) == old.max(1.) {
        window::resize(o, side, implicit(s))
    }
}
fn apply(o: &Obj) {
    if let Some(w) = handle(o) {
        w.set_layer(&spec(o))
    }
}
fn withdraw(o: &Obj) {
    // Restoring on the next engine turn can fold both changes into one commit.
    if window::has_keyboard(o) && spec(o).keyboard == 2 {
        o.state::<Panel>().unwrap().releasing.set(true);
        apply(o)
    }
}
pub(super) fn keyboard_left(o: &Obj) {
    if let Some(panel) = o.state::<Panel>()
        && panel.releasing.take()
    {
        apply(o)
    }
}
pub(super) fn mapping_changed(o: &Obj) {
    if o.is_class(&PANEL) && !o.attached(&ATTACHED).flag(attached::FOCUS) && config(o).render_control {
        apply(o)
    }
}
pub(super) fn spec(o: &Obj) -> LayerSpec {
    use geometry::margins::*;
    let a = o.group(panel::ANCHORS).unwrap();
    let m = o.group(panel::MARGINS).unwrap();
    let margins = Insets { left: m.num(LEFT), top: m.num(TOP), right: m.num(RIGHT), bottom: m.num(BOTTOM) };
    let anchors = u32::from(a.flag(anchors::TOP))
        | u32::from(a.flag(anchors::LEFT)) << 1
        | u32::from(a.flag(anchors::RIGHT)) << 2
        | u32::from(a.flag(anchors::BOTTOM)) << 3;
    // The compositor adds the anchored margin. Reserve the opposite margin here.
    let exclusive_zone = match o.num(panel::MODE) as i32 {
        0 => o.num(panel::ZONE) as i32,
        1 => -1,
        _ => {
            (match anchors {
                1 | 7 => o.num(base::IMPLICIT_HEIGHT) + margins.bottom,
                8 | 14 => o.num(base::IMPLICIT_HEIGHT) + margins.top,
                2 | 11 => o.num(base::IMPLICIT_WIDTH) + margins.right,
                4 | 13 => o.num(base::IMPLICIT_WIDTH) + margins.left,
                _ => 0.,
            }) as i32
        }
    };
    let opts = o.attached(&ATTACHED);
    let mut keyboard = opts.num(attached::KEYBOARD) as u32;
    // On niri, OnDemand in the first buffer commit takes focus even before typing.
    if keyboard == 2
        && (o.state::<Panel>().unwrap().releasing.get()
            || (!opts.flag(attached::FOCUS) && !window::is_mapped(o) && config(o).render_control))
    {
        keyboard = 0;
    }
    LayerSpec {
        anchors,
        margins,
        exclusive_zone,
        layer: opts.num(attached::LAYER) as u32,
        namespace: opts.string(attached::NAMESPACE).to_string(),
        keyboard,
    }
}

#[cfg(all(test, target_os = "linux"))]
#[test]
fn panel_options() {
    let o = crate::tests::qml(
        r#"import Quickshell.Wayland
    PanelWindow {
        anchors { left: true; right: true; top: true }
        implicitHeight: 40
        margins.bottom: 3
        WlrLayershell.namespace: "test"
        WlrLayershell.layer: WlrLayer.Overlay
        WlrLayershell.keyboardFocus: WlrKeyboardFocus.Exclusive
    }"#,
    );
    let s = spec(&o);
    assert_eq!((s.anchors, s.exclusive_zone, s.layer, s.keyboard), (7, 43, 3, 1));
    assert_eq!(s.namespace, "test");
    assert!(o.flag(panel::FOCUSABLE));
    o.set(panel::ZONE, 22);
    assert_eq!(spec(&o).exclusive_zone, 22);
    o.set(panel::MODE, 1);
    assert_eq!(spec(&o).exclusive_zone, -1);
}

#[cfg(all(test, target_os = "linux"))]
#[test]
fn attached_panel_properties() {
    let o = crate::tests::qml(
        r#"import Quickshell.Wayland
 PanelWindow {
    objectName: "editor"
    WlrLayershell.margins { right: 12 }
    WlrLayershell.layer: WlrLayershell.Overlay
    WlrLayershell.exclusiveZone: 31
    property int zone: WlrLayershell.exclusiveZone
 }"#,
    );
    assert_eq!(spec(&o).layer, 3);
    assert_eq!(spec(&o).margins.right, 12.);
    assert_eq!(spec(&o).exclusive_zone, 31);
    o.set(panel::ZONE, 42);
    assert_eq!(o.get_named("zone").unwrap().number(), 42.);
}

#[cfg(all(test, target_os = "linux"))]
#[test]
fn explicit_zero_zone_disables_auto_exclusion() {
    let o = crate::tests::qml(
        r#"import Quickshell.Wayland
PanelWindow {
    anchors { top: true; bottom: true; right: true }
    implicitWidth: 960
    WlrLayershell.exclusiveZone: 0
}"#,
    );
    assert_eq!(spec(&o).exclusive_zone, 0);
    o.set(panel::MODE, 2);
    assert_eq!(spec(&o).exclusive_zone, 960);
    o.set(panel::ZONE, 0);
    assert_eq!(o.num(panel::MODE), 0.);
}

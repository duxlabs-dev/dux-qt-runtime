//! Popup visibility and dialog results. Hidden content keeps its object tree.
use crate::{
    Connections, MODULES,
    buttons::{ABSTRACT, b},
    child,
    control::{PANE, c, pane},
    done, index_at, input,
    navigation::{container, move_item, remove},
    number, register_types,
};
use dux_engine::{Engine, Native, Obj, SigId, Slot, Value, WeakObj, class};
use dux_quick::item::{self, item as i};
use dux_quick::{focus, scene};
use dux_scene::{Point, Rect};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};
pub fn register(e: &Engine) {
    e.provide(Rc::new(scene::InputFilter(intercept)));
    let in_families = |e: &Engine| MODULES.iter().any(|uri| e.is_imported(uri));
    e.provide(Rc::new(scene::ShortcutRules { in_families, silences }));
    register_types!(
        e,
        &[
            ("Popup", &POPUP),
            ("Menu", &MENU),
            ("MenuBar", &BAR),
            ("MenuBarItem", &BAR_ITEM),
            ("MenuItem", &MENU_ITEM),
            ("MenuSeparator", &SEPARATOR),
            ("Dialog", &DIALOG),
            ("DialogButtonBox", &BOX),
            ("Drawer", &DRAWER),
            ("Overlay", &OVERLAY),
            ("ToolTip", &TIP),
        ],
    );
}

/// `CloseOnEscape | CloseOnPressOutside`
pub(crate) const CLOSES_BY_DEFAULT: f64 = 17.;
/// `CloseOnEscape | CloseOnPressOutsideParent`
pub(crate) const CLOSES_OUTSIDE_PARENT: f64 = 18.;

class! {
    pub POPUP "Popup": PANE, mod popup {
        state: |_| Rc::new(Popup::default());
        // In Qt a popup is no Item.
        absent: [
            "data", "resources", "children", "visibleChildren", "states", "transitions", "state", "childrenRect",
            "left", "right", "horizontalCenter", "top", "bottom", "verticalCenter", "baseline", "baselineOffset",
            "activeFocusOnTab", "focusPolicy", "rotation", "transformOriginPoint", "transform", "smooth",
            "antialiasing", "containmentMask", "mutabilityGroup", "layer", "focusReason", "visualFocus",
            "hoverEnabled", "hovered", "wheelEnabled", "mapToItem", "mapFromItem", "mapToGlobal", "mapFromGlobal",
            "grabToImage", "contains", "childAt", "ensurePolished", "update", "polish", "nextItemInFocusChain",
        ];
        props {
            // In the coordinates of the parent. The item's own are those of the overlay.
            X "x": Ty::Real, flag::FINAL;
            Y "y": Ty::Real, flag::FINAL;
            PARENT "parent": Ty::Object("Item"), flag::RESET | flag::FINAL;
            ANCHORS "anchors": Ty::Group(&POPUP_ANCHORS), flag::READONLY | flag::CONSTANT | flag::FINAL;
            // A closed popup remembers the request without taking Item focus.
            FOCUS "focus": Ty::Bool, flag::FINAL;
            OPENED "opened": Ty::Bool, flag::READONLY | flag::FINAL;
            MODAL "modal": Ty::Bool, flag::FINAL;
            DIM "dim": Ty::Bool, flag::RESET | flag::FINAL;
            MARGINS "margins": Ty::Real, flag::RESET | flag::FINAL => Def::Num(-1.);
            TOP "topMargin": Ty::Real, flag::RESET | flag::FINAL => Def::Num(-1.);
            LEFT "leftMargin": Ty::Real, flag::RESET | flag::FINAL => Def::Num(-1.);
            RIGHT "rightMargin": Ty::Real, flag::RESET | flag::FINAL => Def::Num(-1.);
            BOTTOM "bottomMargin": Ty::Real, flag::RESET | flag::FINAL => Def::Num(-1.);
            POLICY "closePolicy": Ty::Int, flag::RESET | flag::FINAL => Def::Num(CLOSES_BY_DEFAULT);
            ENTER "enter": Ty::Object(""), flag::FINAL;
            EXIT "exit": Ty::Object(""), flag::FINAL;
            TYPE "popupType": Ty::Int, flag::FINAL;
        }
        signals {
            WINDOW_CHANGED "windowChanged"("window");
            PALETTE_CREATED "paletteCreated";
            SHOW "aboutToShow";
            HIDE "aboutToHide";
            OPEN "opened";
            CLOSED "closed";
        }
        methods {
            "open()" => |o, _| {
                show(o, true);
                done()
            };
            "close()" => |o, _| {
                show(o, false);
                done()
            };
        }
        enums {
            "ClosePolicy" {
                NoAutoClose = 0, CloseOnPressOutside = 1, CloseOnPressOutsideParent = 2,
                CloseOnReleaseOutside = 4, CloseOnReleaseOutsideParent = 8, CloseOnEscape = 16, CloseMultiple = 32
            }
            "PopupType" { Item = 0, Window = 1, Native = 2 }
        }
    }
}

class! {
    POPUP_ANCHORS "QQuickPopupAnchors", mod anchors {
        state: |_| Rc::new(Anchors);
        props { CENTER "centerIn": Ty::Object("Item"), flag::RESET; }
    }
}
struct Anchors;
impl Native for Anchors {
    fn changed(&self, a: &Obj, _: Slot, _: &Value) {
        if let Some(o) = a.parent() {
            place(&o)
        }
    }
    fn reset(&self, a: &Obj, s: Slot) -> bool {
        a.set(s, Value::Null);
        true
    }
}

class! {
    pub OVERLAY "Overlay": item::ITEM, mod overlay {
        kind: Kind::Abstract("Overlay is an attached type");
        attached: OVERLAY_ATT;
        props{
            MODAL "modal":Ty::Component;
            MODELESS "modeless":Ty::Component;
        }
        signals{PRESSED "pressed";RELEASED "released";}
    }
}

class! {
    OVERLAY_ATT "OverlayAttached", mod layer {
        state: |_| Rc::new(Overlay::default());
        props {
            OVERLAY "overlay": Ty::Object("Item"), flag::COMPUTED|flag::READONLY;
            MODAL "modal": Ty::Component;
            MODELESS "modeless": Ty::Component;
        }
        signals {
            PRESSED "pressed";
            RELEASED "released";
        }
    }
}

class! {
    LAYER "OverlayLayer", mod holder {
        state: |_| Rc::new(Layer::default());
        props { ITEM "item":Ty::Object("Item"); }
    }
}
pub(crate) const ESCAPE: u32 = 0x01000000;
pub(crate) fn closes_on_escape(o: &Obj) -> bool {
    o.num(popup::POLICY) as u32 & 16 != 0
}
pub(crate) fn is_popup(o: &Obj) -> bool {
    o.state::<Popup>().is_some()
}
/// Not closed, and not on the way to it.
fn is_open(o: &Obj) -> bool {
    o.state::<Popup>().unwrap().desired.get()
}
/// The popups a window shows, the last one first.
fn open_in(s: &scene::Scene) -> impl Iterator<Item = Obj> {
    let all: Vec<_> = s.engine().provided::<Open>().iter().flat_map(|open| open.0.borrow().clone()).collect();
    let s = s.clone();
    all.into_iter().rev().filter_map(|o| o.upgrade()).filter(move |o| scene::of(o).as_ref() == Some(&s))
}
fn top(s: &scene::Scene) -> Option<Obj> {
    open_in(s).find(is_open)
}
/// Whether the topmost popup that wants the keys keeps them from the shortcuts of an item.
fn silences(s: &scene::Scene, item: &Obj) -> bool {
    let wants = |o: &Obj| !o.is_class(&TIP) && (o.flag(popup::MODAL) || closes_on_escape(o));
    let Some(front) = open_in(s).find(wants) else { return false };
    !std::iter::successors(Some(item.clone()), item::parent_item).any(|o| o == front)
}
fn update_overlay(s: &scene::Scene) {
    if let Some(layer) = s.content().attached_if(&LAYER).and_then(|a| a.obj(holder::ITEM)) {
        layer.set(i::VISIBLE, !item::children(&layer).is_empty())
    }
}
#[derive(Default)]
struct Layer {
    waiting: RefCell<Vec<WeakObj>>,
}
impl Native for Layer {}

struct FitOverlay;
impl item::Visual for FitOverlay {
    fn polish(&self, layer: &Obj) {
        if let Some(s) = scene::of(layer) {
            item::set_size(layer, s.size().w, s.size().h);
        }
    }
}

fn attached_overlay(s: &scene::Scene, attached: &Obj) -> Option<Obj> {
    // A proxy's content exists before it is parented into a window. The
    // overlay belongs to the backing window, not the detached content.
    let holder = s.content().attached(&LAYER);
    if holder.stored_obj(holder::ITEM).is_none()
        && !s.is_visible()
        && !attached.engine().untracked(|| s.client().content_attached())
    {
        let mut waiting = holder.state::<Layer>().unwrap().waiting.borrow_mut();
        if waiting.is_empty() {
            let id = Rc::new(Cell::new(0));
            let observed = id.clone();
            id.set(s.watch(move |s, change| {
                if change == scene::SceneChange::Visibility && s.is_visible() {
                    s.unwatch(observed.get());
                    let holder = s.content().attached(&LAYER);
                    let list = holder.state::<Layer>().unwrap().waiting.take();
                    for a in list {
                        window_changed(&a);
                    }
                }
            }));
        }
        if !waiting.iter().any(|w| w.is(attached)) {
            waiting.push(attached.downgrade());
        }
        return None;
    }
    Some(overlay(s))
}

fn overlay(s: &scene::Scene) -> Obj {
    let root = s.content();
    let holder = root.attached(&LAYER);
    if let Some(layer) = holder.obj(holder::ITEM) {
        return layer;
    }
    let layer = child(root, &OVERLAY);
    holder.set(holder::ITEM, layer.clone());
    layer.set(i::Z, 1_000_001.);
    layer.set(i::VISIBLE, false);
    if s.is_visible() && !root.engine().untracked(|| s.client().content_attached()) {
        item::set_visual(&layer, &FitOverlay);
        dux_quick::polish::request(&layer);
    } else {
        item::set_size(&layer, s.size().w, s.size().h);
    }
    item::watch(&layer, |layer, change| {
        if change == item::Change::Children
            && let Some(s) = scene::of(layer)
        {
            update_overlay(&s);
        }
    });
    let weak = layer.downgrade();
    s.watch(move |s, change| {
        if matches!(change, scene::SceneChange::Size)
            && let Some(layer) = weak.upgrade()
        {
            item::set_size(&layer, s.size().w, s.size().h);
            item::children(&layer).iter().filter(|c| c.is_class(&POPUP)).for_each(place);
        }
    });
    layer
}
#[derive(Default)]
struct Overlay {
    follows: Cell<bool>,
    /// The last overlay code learned of.
    told: RefCell<WeakObj>,
}

/// The overlay of the window that the object an attached one belongs to is in.
fn overlay_around(attached: &Obj) -> Option<Obj> {
    let of_popup = attached.parent().filter(|p| p.is_class(&POPUP));
    if let Some(p) = of_popup {
        return owner(&p).and_then(|p| scene::of(&p)).and_then(|s| attached_overlay(&s, attached));
    }
    // An item without a window has no overlay, wherever it was made.
    let ends = |p: Obj| {
        let scene = scene::shown_in(&p);
        (scene.is_some() || item::is_item(&p) && !is_popup(&p)).then_some(scene)
    };
    std::iter::successors(attached.parent(), Obj::parent)
        .find_map(ends)
        .flatten()
        .and_then(|s| attached_overlay(&s, attached))
}

fn window_changed(attached: &WeakObj) {
    let Some(a) = attached.upgrade() else { return };
    let now = overlay_around(&a);
    let my = a.state::<Overlay>().unwrap();
    if my.told.borrow().upgrade() != now {
        a.announce(layer::OVERLAY);
    }
}

impl Overlay {
    /// Its owner may be complete, and in a window, before this is.
    fn follow(&self, o: &Obj) {
        if self.follows.replace(true) {
            return;
        }
        if let Some(owner) = o.parent().filter(item::is_item) {
            let weak = o.downgrade();
            if owner.is_class(&POPUP) {
                owner.on(popup::WINDOW_CHANGED, move |_, _| window_changed(&weak));
                return;
            }
            item::watch(&owner, move |_, change| {
                if change == item::Change::Scene {
                    window_changed(&weak);
                }
            });
        }
    }
}

impl Native for Overlay {
    fn complete(&self, o: &Obj) {
        self.follow(o)
    }

    fn read(&self, o: &Obj, s: Slot) -> Value {
        if s != layer::OVERLAY {
            return Value::Undefined;
        }
        self.follow(o);
        let now = overlay_around(o);
        self.told.replace(now.as_ref().map(Obj::downgrade).unwrap_or_default());
        Value::object(now)
    }
}
class! {
    pub DIALOG "Dialog": POPUP, mod dialog {
        state: |_| Rc::new(Dialog::default());
        props {
            TITLE "title": Ty::String, flag::FINAL;
            HEADER "header": Ty::Object("Item"), flag::FINAL;
            FOOTER "footer": Ty::Object("Item"), flag::FINAL;
            BUTTONS "standardButtons": Ty::Int, flag::FINAL;
            RESULT "result": Ty::Int, flag::FINAL;
            HEADER_W "implicitHeaderWidth": Ty::Real, flag::FINAL;
            HEADER_H "implicitHeaderHeight": Ty::Real, flag::FINAL;
            FOOTER_W "implicitFooterWidth": Ty::Real, flag::FINAL;
            FOOTER_H "implicitFooterHeight": Ty::Real, flag::FINAL;
        }
        signals {
            ACCEPTED "accepted";
            REJECTED "rejected";
            APPLIED "applied";
            DISCARDED "discarded";
            RESET "reset";
            HELP "helpRequested";
        }
        methods {
            "accept()" => |o, _| {
                finish(o, 1);
                done()
            };
            "reject()" => |o, _| {
                finish(o, 0);
                done()
            };
            "done(int)" => |o, a| {
                finish(o, number(a, 0) as i32);
                done()
            };
            "standardButton(QPlatformDialogHelper::StandardButton)" => |o, a| Ok(standard(o, number(a, 0) as i32));
        }
        enums {
            "DialogCode" { Rejected = 0, Accepted = 1 }
            "StandardButton" {
                NoButton = 0, Ok = 1024, Save = 2048, SaveAll = 4096, Open = 8192, Yes = 16384,
                YesToAll = 32768, No = 65536, NoToAll = 131072, Abort = 262144, Retry = 524288,
                Ignore = 1048576, Close = 2097152, Cancel = 4194304, Discard = 8388608, Help =
                16777216, Apply = 33554432, Reset = 67108864, RestoreDefaults = 134217728
            }
            "ButtonLayout" {UnknownLayout=-1, WinLayout=0,MacLayout=1,KdeLayout=2,GnomeLayout=3,AndroidLayout=4}
            "ButtonRole" {InvalidRole=-1, AcceptRole=0,RejectRole=1,DestructiveRole=2,ActionRole=3,HelpRole=4,YesRole=5,NoRole=6,ResetRole=7,ApplyRole=8,NRoles=9,AlternateRole=268435456,EOL=-1,Reverse=1073741824,RoleMask=268435455,Stretch=536870912}
            "StandardButtons" {FirstButton=1024,LastButton=134217728,LowestBit=10,HighestBit=27}
        }
    }
}

class! {
    pub BOX "DialogButtonBox": crate::navigation::CONTAINER, mod box_props {
        state: |_| Rc::new(Buttons::default());
        attached:ROLE;
        props {
            BUTTONS "standardButtons": Ty::Int, flag::FINAL;
            POSITION "position": Ty::Int, flag::FINAL => Def::Num(1.);
            LAYOUT "buttonLayout":Ty::Int;
            DEFAULT "defaultButton":Ty::Object("AbstractButton");
            STANDARD "defaultStandardButton":Ty::Int;
            ALIGNMENT "alignment": Ty::Int, flag::RESET | flag::FINAL;
            DELEGATE "delegate": Ty::Component, flag::FINAL;
        }
        signals {
            ACCEPTED "accepted";
            REJECTED "rejected";
            APPLIED "applied";
            DISCARDED "discarded";
            RESET "reset";
            HELP "helpRequested";
            CLICKED "clicked"("button");
        }
        methods {
            "standardButton(QPlatformDialogHelper::StandardButton)" => |o, a| Ok(standard(o, number(a, 0) as i32));
        }
        enums {
            "StandardButton" {
                NoButton = 0, Ok = 1024, Save = 2048, SaveAll = 4096, Open = 8192, Yes = 16384,
                YesToAll = 32768, No = 65536, NoToAll = 131072, Abort = 262144, Retry = 524288,
                Ignore = 1048576, Close = 2097152, Cancel = 4194304, Discard = 8388608, Help =
                16777216, Apply = 33554432, Reset = 67108864, RestoreDefaults = 134217728
            }
            "ButtonLayout" {UnknownLayout=-1, WinLayout=0,MacLayout=1,KdeLayout=2,GnomeLayout=3,AndroidLayout=4}
            "ButtonRole" {InvalidRole=-1, AcceptRole=0,RejectRole=1,DestructiveRole=2,ActionRole=3,HelpRole=4,YesRole=5,NoRole=6,ResetRole=7,ApplyRole=8,NRoles=9,AlternateRole=268435456,EOL=-1,Reverse=1073741824,RoleMask=268435455,Stretch=536870912}
            "StandardButtons" {FirstButton=1024,LastButton=134217728,LowestBit=10,HighestBit=27}
            "Position"{Header=0,Footer=1}
        }
    }
}

class! {
    BUTTON_ID "StandardButton", mod id {
        props {
            ID "idNumber": Ty::Int;
        }
    }
}

/// The Mac's own platform, which offscreen isn't.
fn on_mac(o: &Obj) -> bool {
    dux_quick::host::platform(o.engine()).is_some_and(|p| p.plugin_name() == "cocoa")
}
fn standard(o: &Obj, k: i32) -> Value {
    if o.is_class(&DIALOG) {
        return button_box(o).map_or(Value::Null, |buttons| standard(&buttons, k));
    }
    let mask = o.num(box_props::BUTTONS) as i32;
    if mask & k == 0 {
        return Value::Null;
    }
    for button in o.owned_children() {
        if button.attached_if(&BUTTON_ID).is_some_and(|a| a.num(id::ID) == k as f64) {
            return button.into();
        }
    }
    let given = o.obj(box_props::DELEGATE).and_then(|delegate| {
        let made = dux_engine::builtin::make(&delegate, None, |c| c.set_parent(Some(o)));
        made.map_err(|e| o.engine().warn(&e)).ok()
    });
    let button = given.filter(|c| c.is_class(&ABSTRACT)).unwrap_or_else(|| {
        let own = child(o, &crate::buttons::BUTTON);
        if crate::style::of(o) == crate::Style::Material {
            own.set(crate::buttons::button::FLAT, true);
            crate::material::accentuate(&own, true)
        }
        own
    });
    button.attached(&ROLE).set(role::ROLE, role_for(k));
    button.attached(&BUTTON_ID).set(id::ID, k);
    button.set(
        b::TEXT,
        match k {
            1024 => "OK",
            2048 => "Save",
            4096 => "Save All",
            32768 => "Yes to All",
            131072 => "No to All",
            262144 => "Abort",
            524288 => "Retry",
            1048576 => "Ignore",
            134217728 => "Restore Defaults",
            8192 => "Open",
            16384 => "Yes",
            65536 => "No",
            2097152 => "Close",
            4194304 => "Cancel",
            8388608 if on_mac(o) => "Don't Save",
            8388608 => "Discard",
            16777216 => "Help",
            33554432 => "Apply",
            67108864 => "Reset",
            _ => "",
        },
    );
    button.into()
}

/// The buttons of a dialog are those of its button box, which can be the header or the footer.
fn button_box(o: &Obj) -> Option<Obj> {
    [dialog::FOOTER, dialog::HEADER].into_iter().find_map(|s| o.obj(s).filter(|p| p.is_class(&BOX)))
}

fn answer(o: &Obj, buttons: &Obj, connections: &Connections) {
    let to = |signal: SigId, then: fn(&Obj)| {
        let weak = o.downgrade();
        connections.add(buttons, signal, move |_, _| {
            if let Some(o) = weak.upgrade() {
                then(&o)
            }
        });
    };
    to(box_props::ACCEPTED, |o| finish(o, 1));
    to(box_props::REJECTED, |o| finish(o, 0));
    to(box_props::APPLIED, |o| o.emit(dialog::APPLIED, &[]));
    to(box_props::DISCARDED, |o| o.emit(dialog::DISCARDED, &[]));
    to(box_props::HELP, |o| o.emit(dialog::HELP, &[]));
    to(box_props::RESET, |o| o.emit(dialog::RESET, &[]));
}

#[derive(Default)]
struct Dialog {
    header: Connections,
    footer: Connections,
}
impl Dialog {
    fn follow(&self, o: &Obj, s: Slot) {
        let connections = if s == dialog::HEADER { &self.header } else { &self.footer };
        connections.clear();
        if let Some(buttons) = o.obj(s).filter(|p| p.is_class(&BOX)) {
            buttons.set(box_props::POSITION, i32::from(s == dialog::FOOTER));
            answer(o, &buttons, connections);
            if o.num(dialog::BUTTONS) != 0. {
                buttons.set(box_props::BUTTONS, o.get(dialog::BUTTONS))
            }
        }
    }
}
impl Native for Dialog {
    fn changed(&self, o: &Obj, s: Slot, _: &Value) {
        if matches!(s, dialog::HEADER | dialog::FOOTER) {
            self.follow(o, s)
        }
        if s == dialog::BUTTONS
            && let Some(buttons) = button_box(o)
        {
            buttons.set(box_props::BUTTONS, o.get(s))
        }
    }
}
/// Closes it for a key or a press elsewhere, which is a no to a dialog.
pub(crate) fn dismiss(o: &Obj) {
    if o.is_class(&DIALOG) { finish(o, 0) } else { show(o, false) }
}
fn finish(o: &Obj, result: i32) {
    o.set(dialog::RESULT, result);
    // QtQuick.Dialogs reports the result after hiding. Controls.Dialog emits before its exit transition.
    if o.get_named("_platformPanel").is_some() {
        show(o, false);
        return;
    }
    match result {
        0 => o.emit(dialog::REJECTED, &[]),
        1 => o.emit(dialog::ACCEPTED, &[]),
        _ => {}
    }
    show(o, false)
}

class! {
    pub DRAWER "Drawer": POPUP, mod drawer {
        props {
            EDGE "edge": Ty::Int, flag::FINAL => Def::Num(2.);
            POSITION "position": Ty::Real, flag::FINAL;
            MARGIN "dragMargin": Ty::Real, flag::RESET | flag::FINAL => Def::Num(10.);
            INTERACTIVE "interactive": Ty::Bool, flag::FINAL => Def::Bool(true);
        }
    }
}

class! {
    pub TIP "ToolTip": POPUP, mod tip {
        attached: TIP_ATT;
        props {
            TEXT "text": Ty::String, flag::FINAL;
            DELAY "delay": Ty::Int, flag::FINAL;
            TIMEOUT "timeout": Ty::Int, flag::FINAL => Def::Num(-1.);
        }
        methods {
            "show(QString)(QString,int)" => |o, a| {
                tooltip(o, a);
                done()
            };
            "hide()" => |o, _| {
                show(o, false);
                done()
            };
        }
        enums { "Policy" { Automatic = 0, Manual = 1 } }
    }
}

class! {
    TIP_ATT "ToolTipAttached", mod tip_att {
        state: |_| Rc::new(Attached);
        props {
            TEXT "text": Ty::String;
            DELAY "delay": Ty::Int => Def::Num(700.);
            TIMEOUT "timeout": Ty::Int => Def::Num(10000.);
            VISIBLE "visible": Ty::Bool, flag::COMPUTED|flag::ALWAYS;
            TIP "toolTip": Ty::Object("ToolTip"), flag::READONLY|flag::COMPUTED;
            POLICY "policy": Ty::Int;
        }
        methods {
            "show(QString)(QString,int)" => |o, a| { show_tip(o,a); done() };
            "hide()" => |o, _| { hide_tip(o); done() };
        }
    }
}

// The shared instance follows its current owner. The engine must not hold the
// tooltip alive after the owning window has gone.
#[derive(Default)]
struct SharedTip(RefCell<WeakObj>);
fn attached_tip(o: &Obj) -> Option<Obj> {
    let shared = o.engine().provided_or(SharedTip::default);
    if let Some(t) = shared.0.borrow().upgrade() {
        return Some(t);
    }
    let p = o.parent()?;
    let class = match o.engine().module("QtQuick.Controls")?.find(dux_engine::Atom::new("ToolTip"))? {
        dux_engine::link::TypeLoc::Class(t) => t,
        _ => return None,
    };
    let t = Obj::of(o.engine(), class);
    t.set_parent(Some(&p));
    shared.0.replace(t.downgrade());
    t.on(dux_engine::SigId::changed(i::VISIBLE), |t, _| {
        if let Some(a) = t.parent().and_then(|p| p.attached_if(&TIP_ATT)) {
            a.announce(tip_att::VISIBLE)
        }
    });
    Some(t)
}
fn show_tip(a: &Obj, args: &[Value]) {
    let (Some(t), Some(owner)) = (attached_tip(a), a.parent()) else { return };
    let old = t.parent();
    t.set_parent(Some(&owner));
    if item::is_item(&owner) {
        item::set_parent_item(&t, Some(&owner))
    }
    t.set(tip::DELAY, a.get(tip_att::DELAY));
    t.set(tip::TIMEOUT, a.get(tip_att::TIMEOUT));
    if args.is_empty() {
        t.set(tip::TEXT, a.get(tip_att::TEXT))
    }
    if old.as_ref() != Some(&owner) && t.flag(i::VISIBLE) {
        if let Some(previous) = old.and_then(|p| p.attached_if(&TIP_ATT)) {
            previous.announce(tip_att::VISIBLE)
        }
        a.announce(tip_att::VISIBLE)
    }
    tooltip(&t, args)
}
fn owned_tip(a: &Obj) -> Option<Obj> {
    let shared = a.engine().provided::<SharedTip>()?;
    shared.0.borrow().upgrade().filter(|t| t.parent() == a.parent())
}
fn hide_tip(a: &Obj) {
    if let Some(t) = owned_tip(a) {
        show(&t, false)
    }
}
struct Attached;
impl Native for Attached {
    fn read(&self, o: &Obj, s: Slot) -> Value {
        match s {
            tip_att::TIP => Value::object(attached_tip(o)),
            tip_att::VISIBLE => owned_tip(o).is_some_and(|t| t.flag(i::VISIBLE)).into(),
            _ => Value::Undefined,
        }
    }
    fn filter(&self, o: &Obj, s: Slot, v: Value) -> Option<Value> {
        if s == tip_att::VISIBLE {
            if v.truthy() {
                show_tip(o, &[])
            } else {
                hide_tip(o)
            }
            return None;
        }
        Some(v)
    }
    fn changed(&self, o: &Obj, s: Slot, _: &Value) {
        if let Some(t) = owned_tip(o) {
            match s {
                tip_att::TEXT => t.set(tip::TEXT, o.get(s)),
                tip_att::DELAY => t.set(tip::DELAY, o.get(s)),
                tip_att::TIMEOUT => t.set(tip::TIMEOUT, o.get(s)),
                _ => {}
            }
        }
    }
}
fn tooltip(o: &Obj, a: &[Value]) {
    if let Some(text) = a.first() {
        o.set(tip::TEXT, text.text())
    }
    if let Some(ms) = a.get(1).map(Value::number).filter(|ms| *ms >= 0.) {
        o.set(tip::TIMEOUT, ms)
    }
    show(o, true)
}

fn show_later(o: &Obj) {
    let me = o.downgrade();
    let open = move || {
        if let Some(o) = me.upgrade().filter(|o| !o.is_destroyed()) {
            show_now(&o, true)
        }
    };
    set_timer(o, Some(o.engine().after(Duration::from_millis(o.num(tip::DELAY) as u64), open)));
}

/// For `timeout` from now, or until it is hidden when there is none.
fn show_for_a_while(o: &Obj) {
    let ms = o.num(tip::TIMEOUT);
    let me = o.downgrade();
    let hide = move || {
        if let Some(o) = me.upgrade().filter(|o| !o.is_destroyed()) {
            show(&o, false)
        }
    };
    set_timer(o, (ms > 0.).then(|| o.engine().after(Duration::from_millis(ms as u64), hide)));
}

fn set_timer(o: &Obj, timer: Option<u64>) {
    if let Some(old) = o.state::<Popup>().unwrap().timer.replace(timer) {
        o.engine().cancel(old)
    }
}

class! {
    pub MENU "Menu": POPUP, mod menu {
        props {
            COLLAPSE "separatorsCollapsible": Ty::Bool => Def::Bool(true);
            TITLE "title": Ty::String, flag::FINAL;
            CASCADE "cascade": Ty::Bool, flag::RESET | flag::FINAL => Def::Bool(true);
            OVERLAP "overlap": Ty::Real, flag::FINAL;
            DELEGATE "delegate": Ty::Component, flag::FINAL;
            COUNT "count": Ty::Int, flag::READONLY | flag::FINAL;
            CURRENT "currentIndex": Ty::Int, flag::FINAL => Def::Num(-1.);
            MODEL "contentModel": Ty::Var, flag::READONLY | flag::FINAL;
            PARENT "parentMenu": Ty::Object("Menu"), flag::FINAL;
            ICON "icon": Ty::Group(&crate::buttons::ICON), flag::FINAL;
        }
        methods {
            "popup(QPointF)(QPointF,QQuickItem*)(double,double)(double,double,QQuickItem*)()(QQuickItem*)(QQuickItem*,QQuickItem*)(QQuickItem*,QPointF)(QQuickItem*,QPointF,QQuickItem*)(QQuickItem*,double,double)(QQuickItem*,double,double,QQuickItem*)" => |o, a| {
                popup_at(o, a);
                done()
            };
            "dismiss()" => |o, _| {
                show(o, false);
                done()
            };
            "itemAt(int)" => |o, a| Ok(Value::object(entry_at(o, a)));
            "actionAt(int)" => |o, a| {
                Ok(Value::object(
                    entry_at(o, a).filter(|m| m.is_class(&ABSTRACT)).and_then(|m| m.obj(b::ACTION)),
                ))
            };
            "menuAt(int)" => |o, a| {
                Ok(Value::object(entry_at(o, a).filter(|m| m.is_class(&MENU))))
            };
            "addItem(QQuickItem*)" => |o, a| {
                add(o, a, usize::MAX);
                done()
            };
            "insertItem(int,QQuickItem*)" => |o, a| {
                add(o, a.get(1..).unwrap_or_default(), index_at(a, 0).unwrap_or(usize::MAX));
                done()
            };
            "addAction(QQuickAction*)" => |o, a| {
                add(o, a, usize::MAX);
                done()
            };
            "addMenu(QQuickMenu*)" => |o, a| {
                add(o, a, usize::MAX);
                done()
            };
            "moveItem(int,int)" => |o, a| {
                move_item(o, a);
                done()
            };
            "insertAction(int,QQuickAction*)" => |o, a| {
                add(o, a.get(1..).unwrap_or_default(), index_at(a, 0).unwrap_or(usize::MAX));
                done()
            };
            "insertMenu(int,QQuickMenu*)" => |o, a| {
                add(o, a.get(1..).unwrap_or_default(), index_at(a, 0).unwrap_or(usize::MAX));
                done()
            };
            "removeAction(QQuickAction*)" => |o, a| {
                if let Some(action) = a.first().and_then(Value::as_object)
                    && let Some(m) = entries(o)
                        .iter()
                        .find(|m| m.is_class(&ABSTRACT) && m.obj(b::ACTION).as_ref() == Some(&action))
                {
                    remove(o, m);
                    m.destroy_later()
                }
                done()
            };
            "removeMenu(QQuickMenu*)" => |o, a| {
                if let Some(m) = a.first().and_then(Value::as_object)
                    && remove(o, &m)
                {
                    m.destroy_later()
                }
                done()
            };
            "takeAction(int)" => |o, a| {
                let Some(m) = entry_at(o, a).filter(|m| m.is_class(&ABSTRACT)) else {
                    return Ok(Value::Null);
                };
                let result = m.get(b::ACTION);
                remove(o, &m);
                m.destroy_later();
                Ok(result)
            };
            "takeMenu(int)" => |o, a| {
                let m = entry_at(o, a).filter(|m| m.is_class(&MENU));
                if let Some(m) = &m {
                    remove(o, m);
                }
                Ok(Value::object(m))
            };
            "removeItem(QQuickItem*)" => |o, a| {
                if let Some(m) = a.first().and_then(Value::as_object)
                    && remove(o, &m)
                {
                    m.destroy_later()
                }
                done()
            };
            "takeItem(int)" => |o, a| {
                let m = entry_at(o, a);
                if let Some(m) = &m {
                    remove(o, m);
                }
                Ok(Value::object(m))
            };
        }
    }
}

class! {
    pub MENU_ITEM "MenuItem": ABSTRACT, mod menu_item {
        props {
            MENU "menu": Ty::Object("Menu"), flag::FINAL;
            SUB "subMenu": Ty::Object("Menu"), flag::FINAL;
            HIGHLIGHT "highlighted": Ty::Bool, flag::FINAL;
            ARROW "arrow": Ty::Object("Item"), flag::FINAL | flag::DELAYED;
            IMPLICIT_PADDING "implicitTextPadding": Ty::Real;
            TEXT_PADDING "textPadding": Ty::Real;
        }
        signals {
            TRIGGERED "triggered";
        }
    }
}

class! {
    pub SEPARATOR "MenuSeparator": CONTROL_BASE, mod separator {}
}

use crate::control::CONTROL as CONTROL_BASE;
fn entries(o: &Obj) -> Vec<Obj> {
    if let Value::List(l) = o.get(pane::DATA) {
        l.to_vec().into_iter().filter(|m| !m.is_class(&dux_quick::repeater::REPEATER)).collect()
    } else {
        vec![]
    }
}
fn entry_at(o: &Obj, a: &[Value]) -> Option<Obj> {
    entries(o).get(index_at(a, 0)?).cloned()
}
/// Opens a menu at a place in its parent or where the pointer is, with the entry there that is named last.
fn popup_at(o: &Obj, a: &[Value]) {
    if let Some(parent) = a.first().and_then(Value::as_object).filter(item::is_item) {
        o.set(popup::PARENT, parent)
    }
    let mut numbers = a.iter().filter_map(Value::as_number);
    let point = a.iter().find_map(|v| match v {
        Value::Point(p) | Value::IntPoint(p) => Some(*p),
        _ => None,
    });
    let given = point.or_else(|| Some(Point::new(numbers.next()?, numbers.next()?)));
    let under_pointer = || {
        let parent = owner(o)?;
        Some(dux_quick::pointer::to_local(&parent, scene::of(&parent)?.pointer()?))
    };
    let named = a.iter().skip(1).last().and_then(Value::as_object);
    let current = entries(o).into_iter().enumerate().find(|(_, m)| named.as_ref() == Some(m));
    if let Some(at) = given.or_else(under_pointer) {
        o.set(popup::X, at.x);
        o.set(popup::Y, at.y - current.as_ref().map_or(0., |(_, m)| m.num(i::Y)))
    }
    show(o, true);
    if let Some((index, _)) = current {
        o.set(menu::CURRENT, index)
    }
}
fn add(o: &Obj, a: &[Value], at: usize) {
    if let Some(m) = a.first().and_then(Value::as_object)
        && let Value::List(l) = o.get(pane::DATA)
    {
        l.edit(|v| v.insert(at.min(v.len()), m));
        o.list_changed(pane::DATA)
    }
}
class! {
    pub(crate) MENU_VIEW "BasicMenuView": dux_quick::flickable::FLICKABLE, mod menu_view {}
}
pub(crate) fn menu_view(o: &Obj) -> Obj {
    let f = child(o, &MENU_VIEW);
    f.set(i::CLIP, true);
    let bar = child(o, &crate::scroll::INDICATOR);
    item::set_parent_item(&bar, Some(&f));
    f.attached(&crate::scroll::INDICATOR_ATT).set(crate::scroll::indicator_attached::Y, bar);
    f
}
fn sync_menu(o: &Obj) {
    let view = o.obj(c::CONTENT);
    let viewport = view.as_ref().filter(|v| v.is_class(&MENU_VIEW));
    let parent = viewport.and_then(dux_quick::flickable::content_item).or_else(|| view.clone());
    let heights = &o.state::<Popup>().unwrap().heights;
    item::unwatch_all(heights.take());
    let mut all = entries(o);
    let mut last: Option<Obj> = None;
    // Only the first separator between two runs of entries occupies space.
    let end = all.iter().rposition(|m| !m.is_class(&SEPARATOR)).unwrap_or(0);
    let mut after_item = false;
    for (idx, m) in all.iter_mut().enumerate() {
        if m.is_class(&crate::buttons::ACTION) {
            let item = child(o, &MENU_ITEM);
            item.set(b::ACTION, m.clone());
            *m = item;
        }
        if m.is_class(&MENU_ITEM) && m.obj(menu_item::MENU).as_ref() != Some(o) {
            m.set(menu_item::MENU, o.clone());
            let w = o.downgrade();
            m.on(b::CLICKED, move |_, _| {
                if let Some(o) = w.upgrade() {
                    show(&o, false)
                }
            });
        }
        if item::is_item(m) {
            item::set_parent_item(m, parent.as_ref());
            if viewport.is_some() && m.is_class(&SEPARATOR) && crate::control::basic(m, c::CONTENT) {
                let show = !o.flag(menu::COLLAPSE) || after_item && idx < end;
                m.set(i::VISIBLE, show);
                item::fit(m, m.num(i::WIDTH), if show { m.num(i::IMPLICIT_HEIGHT) } else { 0. });
            }
            after_item = !m.is_class(&SEPARATOR);
            // An action's item is made only here, after those the menu came with.
            if let Some(before) = last.replace(m.clone()) {
                item::place(m, &before, true)
            }
            if crate::control::basic(o, c::CONTENT) && !item::has_width(m) {
                item::fit(m, o.num(c::AVAILABLE_W), m.num(i::HEIGHT));
            }
        }
    }
    stack_entries(o, &all);
    if crate::control::basic(o, c::CONTENT) {
        let watched = all.iter().filter(|m| item::is_item(m)).map(|m| (m.downgrade(), watch_height(m, o)));
        heights.borrow_mut().extend(watched);
    }
    o.set(menu::COUNT, all.len());
    if let Value::List(l) = o.get(pane::DATA) {
        let mut entries = all.iter();
        l.edit(|v| {
            for m in v.iter_mut().filter(|m| !m.is_class(&dux_quick::repeater::REPEATER)) {
                if let Some(e) = entries.next() {
                    *m = e.clone()
                }
            }
        });
        o.set(menu::MODEL, Value::List(dux_engine::ObjList::detached(all)))
    }
}
/// Puts a menu's entries below each other.
fn stack_entries(o: &Obj, all: &[Obj]) {
    let items = || all.iter().filter(|m| item::is_item(m));
    let mut y = 0.;
    for m in items() {
        m.set(i::Y, y);
        y += m.num(i::HEIGHT) + o.num(c::SPACING)
    }
    let Some(content) = o.obj(c::CONTENT).filter(|_| crate::control::basic(o, c::CONTENT)) else { return };
    let height = (y - o.num(c::SPACING)).max(0.);
    let width = if content.is_class(&MENU_VIEW) {
        content.set(dux_quick::flickable::flickable::CONTENT_HEIGHT, height);
        0.
    } else {
        items().map(|m| m.num(i::IMPLICIT_WIDTH)).fold(0f64, f64::max)
    };
    item::set_implicit_size(&content, width, height);
}
fn watch_height(entry: &Obj, o: &Obj) -> u64 {
    let weak = o.downgrade();
    item::watch(entry, move |m, change| {
        if let item::Change::Geometry(before) = change
            && before.h != m.num(i::HEIGHT)
            && let Some(o) = weak.upgrade()
        {
            stack_entries(&o, &entries(&o))
        }
    })
}
#[derive(Default)]
struct Popup {
    outside_press: Cell<Option<(u64, bool)>>,
    label: RefCell<WeakObj>,
    previous: RefCell<WeakObj>,
    desired: Cell<bool>,
    /// Of a tool tip, before it shows or until it hides.
    timer: Cell<Option<u64>>,
    /// It had the focus when it began to close.
    gives_back: Cell<bool>,
    explicit_dim: Cell<bool>,
    margins: Cell<u8>,
    inherited: Cell<Option<Slot>>,
    writing: Cell<bool>,
    /// What `x` and `y` were set to. The properties hold where the margins let it be.
    asked: Cell<(Option<f64>, Option<f64>)>,
    placing: Cell<bool>,
    /// `show` is writing `visible`.
    showing: Cell<bool>,
    /// `aboutToShow` goes out between showing and telling of it.
    announces: Cell<bool>,
    /// It can go above its parent when there is more room.
    can_go_above: Cell<bool>,
    /// The parent, for its window, and while it is open what the parent is in, for where that is.
    follows: Watches,
    /// The entries of a menu.
    heights: Watches,
    dimmer: RefCell<WeakObj>,
    window: RefCell<WeakObj>,
}
impl Popup {
    fn make_label(&self, o: &Obj) {
        if !o.is_class(&TIP) || !crate::control::basic(o, c::CONTENT) {
            return;
        }
        let text = child(o, &dux_quick::text::TEXT);
        self.label.replace(text.downgrade());
        text.set(dux_quick::text::text::TEXT, o.get(tip::TEXT));
        text.set(dux_quick::text::text::FONT, o.get(c::FONT));
        o.set(c::CONTENT, text);
    }
}
impl Native for Popup {
    fn write_group(&self, o: &Obj, slot: Slot, value: &Value) -> bool {
        o.is_class(&MENU) && slot == menu::ICON && crate::buttons::copy_icon(o, slot, value)
    }
    fn make_default(&self, o: &Obj, s: Slot) {
        if s == c::CONTENT {
            self.make_label(o)
        }
    }
    fn begin(&self, o: &Obj) {
        scene::set_buttons(o, !0);
        focus::set_scope(o);
        focus::set_fence(o, true);
        item::set_apart(o, popup::PARENT);
        self.showing.set(true);
        o.set(i::VISIBLE, false);
        self.showing.set(false);
        if o.is_class(&DRAWER) || o.is_class(&DIALOG) || o.is_class(&MENU) {
            o.set(popup::FOCUS, true)
        }
        if o.is_class(&DRAWER) {
            o.set(popup::MODAL, true);
            o.set(popup::POLICY, 20)
        }
        if o.state::<crate::Styled>().is_some() && crate::style::of(o) == crate::Style::Basic {
            if o.is_class(&TIP) {
                o.set(popup::POLICY, 26);
                o.set(popup::MARGINS, 6.);
                o.set(c::PADDING, 6.);
            } else if o.is_class(&MENU) {
                o.set(popup::MARGINS, 0.);
                o.set(c::PADDING, 0.);
            } else if o.is_class(&DRAWER) {
                o.set(c::PADDING, 0.)
            }
        }
    }
    fn filter(&self, o: &Obj, s: Slot, v: Value) -> Option<Value> {
        if s == i::VISIBLE && !self.showing.get() && !item::is_settling(o) {
            if o.is_complete() {
                show(o, item::wants_visible(o))
            }
            return None;
        }
        if matches!(s, popup::X | popup::Y) && !self.placing.get() {
            let (x, y) = self.asked.get();
            let to = Some(v.number());
            self.asked.set(if s == popup::X { (to, y) } else { (x, to) });
            // As in Qt, they tell where it is, or was when last open.
            place(o);
            return None;
        }
        if (popup::TOP..=popup::BOTTOM).contains(&s) && self.inherited.take() != Some(s) {
            self.margins.set(self.margins.get() | (1 << (s - popup::TOP)))
        }
        if s == popup::DIM && !self.writing.take() {
            self.explicit_dim.set(true)
        }
        Some(v)
    }
    fn complete(&self, o: &Obj) {
        if o.obj(item::item::PALETTE).is_some() {
            o.emit(popup::PALETTE_CREATED, &[])
        }
        // The overlay can still be null while the document has no window.
        if owner(o).is_none() && o.parent().is_some() {
            o.set(popup::PARENT, Value::object(declared_in(o)));
        }
        self.make_label(o);
        if o.is_class(&MENU) {
            crate::navigation::follow_repeaters(o);
            sync_menu(o)
        }
        if item::wants_visible(o) {
            show(o, true)
        }
    }
    fn changed(&self, o: &Obj, s: Slot, _: &Value) {
        if s == i::VISIBLE && self.announces.take() {
            about_to_show(o)
        }
        if o.is_class(&TIP)
            && let to = match s {
                tip::TEXT => dux_quick::text::text::TEXT,
                c::FONT => dux_quick::text::text::FONT,
                _ => usize::MAX,
            }
            && to != usize::MAX
            && let Some(text) = self.label.borrow().upgrade()
        {
            text.set(to, o.get(s));
        }
        if o.is_class(&MENU) && s == c::AVAILABLE_W && crate::control::basic(o, c::CONTENT) {
            for m in entries(o) {
                if item::is_item(&m) && !item::has_width(&m) {
                    item::fit(&m, o.num(s), m.num(i::HEIGHT));
                }
            }
        }
        if o.is_class(&MENU) && s == menu::COLLAPSE && o.is_complete() {
            sync_menu(o)
        }
        if o.is_class(&MENU) && s == menu::CURRENT {
            let current = o.num(s) as usize;
            for (i, m) in entries(o).into_iter().enumerate() {
                if m.is_class(&MENU_ITEM) {
                    m.set(menu_item::HIGHLIGHT, i == current && o.num(s) >= 0.)
                }
            }
        }
        if o.is_class(&TIP) && s == tip::TIMEOUT && o.flag(i::VISIBLE) {
            show_for_a_while(o)
        }
        if o.is_class(&DRAWER) && matches!(s, drawer::INTERACTIVE | popup::MODAL) {
            let takes = o.flag(drawer::INTERACTIVE) || o.flag(popup::MODAL);
            scene::set_buttons(o, if takes { !0 } else { 0 })
        }
        if s == popup::MARGINS {
            for side in popup::TOP..=popup::BOTTOM {
                if self.margins.get() & (1 << (side - popup::TOP)) == 0 {
                    self.inherited.set(Some(side));
                    o.set(side, o.get(s));
                }
            }
        }
        if s == popup::MODAL && !self.explicit_dim.get() {
            self.writing.set(true);
            o.set(popup::DIM, o.flag(s))
        }
        if s == popup::MODAL {
            // Nothing behind it takes a press over that nothing in it wants.
            scene::set_keeps_grab(o, o.flag(s));
            scene::set_shields(o, o.flag(s))
        }
        if s == popup::PARENT {
            follow(o);
            tell_window(o);
            if window(o).is_none() {
                crate::inherited_font::window_came(o)
            }
        }
        // Content can acquire its implicit size after the opening transition starts.
        if matches!(s, i::WIDTH | i::HEIGHT | i::IMPLICIT_WIDTH | i::IMPLICIT_HEIGHT)
            || (popup::TOP..=popup::BOTTOM).contains(&s)
            || s == popup::PARENT
        {
            place(o)
        }
        if matches!(s, popup::DIM | popup::MODAL) && o.flag(i::VISIBLE) {
            dim(o)
        }
    }
    fn reset(&self, o: &Obj, s: Slot) -> bool {
        if s == popup::DIM {
            self.explicit_dim.set(false);
            self.writing.set(true);
            o.set(s, o.flag(popup::MODAL));
        } else if (popup::TOP..=popup::BOTTOM).contains(&s) {
            self.margins.set(self.margins.get() & !(1 << (s - popup::TOP)));
            self.inherited.set(Some(s));
            o.set(s, o.get(popup::MARGINS));
        } else if s == popup::PARENT {
            // Where it is declared.
            let window = o.parent().filter(|p| p.is_class(&crate::application::APPLICATION));
            let body = window.and_then(|w| w.obj(crate::application::app::BODY));
            o.set(s, Value::object(body.or_else(|| declared_in(o))));
        } else {
            return false;
        }
        true
    }
    fn leaving(&self, o: &Obj) {
        leave_stack(o);
        set_timer(o, None);
        self.gives_back.set(self.gives_back.get() || has_focus(o));
        give_back(o);
        unfollow(o);
        undim(o);
    }
    fn list_changed(&self, o: &Obj, s: Slot) {
        if o.is_class(&MENU) && s == pane::DATA && o.is_complete() {
            sync_menu(o)
        }
    }
}

fn declared_in(o: &Obj) -> Option<Obj> {
    let p = o.parent()?;
    if item::is_item(&p) { Some(p) } else { scene::owned_by(&p).map(|s| s.content().clone()) }
}

fn owner(o: &Obj) -> Option<Obj> {
    o.obj(popup::PARENT)
}

/// The window it opens in. A closed popup is in none itself.
pub(crate) fn window(o: &Obj) -> Option<Obj> {
    owner(o).and_then(|p| scene::of(&p))?.owner()
}

fn tell_window(o: &Obj) {
    let now = window(o);
    let before = &o.state::<Popup>().unwrap().window;
    if before.borrow().upgrade() != now {
        before.replace(now.as_ref().map(Obj::downgrade).unwrap_or_default());
        crate::inherited_font::window_came(o);
        entries(o).iter().filter(|m| m.is_class(&MENU)).for_each(crate::inherited_font::window_came);
        o.emit(popup::WINDOW_CHANGED, &[Value::object(now)])
    }
}

pub(crate) type Watches = RefCell<Vec<(WeakObj, u64)>>;
fn unfollow(o: &Obj) {
    item::unwatch_all(o.state::<Popup>().unwrap().follows.take())
}

/// Watches the parent, and while the popup is open all that can move it.
fn follow(o: &Obj) {
    unfollow(o);
    let state = o.state::<Popup>().unwrap();
    let mut at = owner(o);
    let mut first = true;
    while let Some(p) = at {
        let weak = o.downgrade();
        let id = item::watch(&p, move |_, change| {
            let Some(o) = weak.upgrade() else { return };
            match change {
                item::Change::Geometry(_) => place(&o),
                item::Change::Parent => {
                    follow(&o);
                    place(&o)
                }
                item::Change::Scene if first => {
                    tell_window(&o);
                    // Its window has come, or gone.
                    if is_open(&o) {
                        return follow_owner(&o);
                    }
                    if o.is_complete() && item::wants_visible(&o) {
                        show(&o, true)
                    }
                }
                _ => {}
            }
        });
        state.follows.borrow_mut().push((p.downgrade(), id));
        if !state.desired.get() {
            break;
        }
        first = false;
        at = item::parent_item(&p);
    }
}

pub(crate) fn let_go_above(o: &Obj) {
    o.state::<Popup>().unwrap().can_go_above.set(true)
}

/// Moves an open popup to where its `x` and `y`, its anchors and its margins want it, in the overlay.
fn place(o: &Obj) {
    let state = o.state::<Popup>().unwrap();
    if state.placing.get() {
        return;
    }
    let Some(parent) = owner(o) else { return };
    let asked = state.asked.get();
    let (implicit_w, implicit_h) = (o.num(i::IMPLICIT_WIDTH), o.num(i::IMPLICIT_HEIGHT));
    let tip = o.is_class(&TIP) && o.state::<crate::Styled>().is_some();
    let above = if crate::style::of(o) == crate::Style::Material { 24. } else { 3. };
    let x = asked.0.unwrap_or(if tip { (parent.num(i::WIDTH) - implicit_w) / 2. } else { 0. });
    let y = asked.1.unwrap_or(if tip { -implicit_h - above } else { 0. });
    let (Some(layer), true) = (item::parent_item(o), o.flag(i::VISIBLE)) else { return };
    let up = item::to_scene(&parent);
    let Some(down) = up.inverse() else { return };
    let (own_w, own_h) = (item::has_width(o), item::has_height(o));
    let w = if !own_w && implicit_w > 0. { implicit_w } else { o.num(i::WIDTH) };
    let h = if !own_h && implicit_h > 0. { implicit_h } else { o.num(i::HEIGHT) };
    let at = |x: f64, y: f64| up.map(Point::new(x, y));
    let from = at(x, y);
    let mut r = Rect::new(from.x, from.y, w, h);
    let center = o.has_group(popup::ANCHORS).then(|| o.group(popup::ANCHORS)?.obj(anchors::CENTER)).flatten();
    if let Some(c) = &center {
        if *c != parent && *c != layer {
            return o.warn("Popup can only be centered within its immediate parent or Overlay.overlay");
        }
        let middle = |v: f64| (v / 2.).round();
        let m = item::to_scene(c).map(Point::new(middle(c.num(i::WIDTH)), middle(c.num(i::HEIGHT))));
        (r.x, r.y) = (m.x - w / 2., m.y - h / 2.);
    }
    let size = item::local_rect(&layer);
    if o.is_class(&DRAWER) {
        match o.num(drawer::EDGE) as i32 {
            1 => r.y = 0.,
            4 => r.x = size.w - w,
            8 => r.y = size.h - h,
            _ => r.x = 0.,
        }
    }
    let above = state.can_go_above.get().then(|| at(x, parent.num(i::HEIGHT) - y - h).y);
    let (left, right) = (o.num(popup::LEFT), o.num(popup::RIGHT));
    let (top, bottom) = (o.num(popup::TOP), o.num(popup::BOTTOM));
    let across = keep_in(r.x, w, size.w, (left, right), None, implicit_w > 0.);
    let along = keep_in(r.y, h, size.h, (top, bottom), above, implicit_h > 0.);
    let fitted = (if own_w { w } else { across.1 }, if own_h { h } else { along.1 });
    let to = Point::new(across.0, along.0);
    state.placing.set(true);
    if fitted != (o.num(i::WIDTH), o.num(i::HEIGHT)) && !(own_w && own_h) {
        item::fit(o, fitted.0, fitted.1)
    }
    item::set_position(o, to);
    // Qt gives this one in the overlay's coordinates.
    let to = if center.as_ref() == Some(&layer) { to } else { down.map(to) };
    o.set(popup::X, to.x);
    o.set(popup::Y, to.y);
    state.placing.set(false);
}

/// Where a popup goes along one axis, and how long it may be. A margin of less than 0 lets it leave the window there
/// as long as its size is its own.
fn keep_in(at: f64, size: f64, room: f64, margins: (f64, f64), other: Option<f64>, bends: bool) -> (f64, f64) {
    let (lo, hi) = (margins.0.max(0.), room - margins.1.max(0.));
    let shown = |at: f64| (at + size).min(hi) - at.max(lo);
    let fits = |at: f64| at >= lo && at + size <= hi;
    let mut at = at;
    if let Some(other) = other
        && !fits(at)
        && shown(other) > shown(at)
    {
        at = other
    }
    if margins.0 >= 0. && at < lo {
        at = lo
    }
    if margins.1 >= 0. && at + size > hi {
        at = hi - size
    }
    if !bends {
        return (at, size);
    }
    // Its own size, not what is left of it after adding and taking away `at`.
    if fits(at) {
        return (at, size);
    }
    let long = shown(at);
    (at.max(if long > 0. { lo } else { at }), if long > 0. { long } else { size })
}

/// Puts what darkens the window under a popup with `dim`.
fn dim(o: &Obj) {
    undim(o);
    let Some(layer) = item::parent_item(o).filter(|_| o.flag(popup::DIM)) else { return };
    let modal = o.flag(popup::MODAL);
    let own = o.attached_if(&OVERLAY_ATT).and_then(|a| a.obj(if modal { layer::MODAL } else { layer::MODELESS }));
    let made = match own {
        Some(c) => dux_engine::builtin::make(&c, None, |d| d.set_parent(Some(o))).map_err(|e| o.engine().warn(&e)).ok(),
        None if o.state::<crate::Styled>().is_some() => {
            let d = Obj::of(o.engine(), &dux_quick::rectangle::RECTANGLE);
            d.set_parent(Some(o));
            d.set(dux_quick::rectangle::rect::COLOR, crate::style::dim_color(o, modal));
            Some(d)
        }
        None => None,
    };
    let Some(d) = made.filter(item::is_item) else { return };
    d.set(i::Z, o.get(i::Z));
    item::set_geometry(&d, item::local_rect(&layer));
    item::show_in(&d, Some(&layer));
    item::place(&d, o, false);
    o.state::<Popup>().unwrap().dimmer.replace(d.downgrade());
}

fn undim(o: &Obj) {
    if let Some(d) = o.state::<Popup>().unwrap().dimmer.take().upgrade() {
        d.destroy()
    }
}

/// Shows it in the overlay, or takes it out again.
fn set_shown(o: &Obj, layer: Option<&Obj>) {
    let state = o.state::<Popup>().unwrap();
    item::show_in(o, layer);
    state.showing.set(true);
    o.set(i::VISIBLE, layer.is_some());
    state.showing.set(false);
    if layer.is_some() {
        dim(o);
    } else {
        undim(o)
    }
}

pub fn show(o: &Obj, visible: bool) {
    if o.is_class(&TIP) && !(visible && is_open(o)) {
        set_timer(o, None);
        if visible && o.num(tip::DELAY) > 0. {
            return show_later(o);
        }
    }
    show_now(o, visible)
}

/// An open popup goes and comes back with the popup it was declared in.
fn follow_owner(o: &Obj) {
    let layer = owner(o).and_then(|p| scene::of(&p)).map(|s| overlay(&s));
    if layer.is_some() == o.flag(i::VISIBLE) {
        return;
    }
    set_shown(o, layer.as_ref());
    o.set(popup::OPENED, layer.is_some());
    if layer.is_some() {
        place(o);
        o.emit(popup::OPEN, &[])
    }
}

fn show_now(o: &Obj, visible: bool) {
    let state = o.state::<Popup>().unwrap();
    let scene = owner(o).and_then(|p| scene::of(&p));
    // It opens once there is a window.
    if visible && scene.is_none() {
        state.showing.set(true);
        o.set(i::VISIBLE, true);
        state.showing.set(false);
        return;
    }
    if state.desired.replace(visible) == visible {
        return;
    }
    follow(o);
    dux_quick::view_transition::cancel(o);
    if visible && o.is_class(&DIALOG) && o.get_named("_platformPanel").is_some() {
        o.set(dialog::RESULT, 0);
    }
    if visible {
        // Content can take focus later, even when the popup opens without requesting it.
        if let Some(s) = &scene {
            state.previous.replace(s.focus_item().map(|p| p.downgrade()).unwrap_or_default());
        }
        let was_shown = o.flag(i::VISIBLE);
        // As in Qt, it reads as open in `aboutToShow`, unless it was still closing.
        o.set_quiet(popup::OPENED, !was_shown);
        state.announces.set(true);
        set_shown(o, scene.map(|s| overlay(&s)).as_ref());
        if state.announces.take() {
            about_to_show(o);
            o.announce(i::VISIBLE)
        }
        if !state.desired.get() || o.is_destroyed() {
            return;
        }
        if o.is_class(&TIP) {
            show_for_a_while(o)
        }
        if o.flag(popup::FOCUS) && scene::of(o).is_some() {
            if o.is_class(&DIALOG)
                && focus::scoped_item(o).is_none()
                && let Some(buttons) = o.obj(dialog::FOOTER).filter(|p| p.is_class(&BOX))
            {
                focus::set(&buttons, true, focus::POPUP)
            }
            focus::force(o, 4);
        }
    } else {
        if o.is_class(&MENU) {
            o.set(menu::CURRENT, -1)
        }
        o.set_quiet(popup::OPENED, false);
        state.gives_back.set(has_focus(o));
        state.outside_press.set(None);
        if state.gives_back.get() {
            focus::set(o, false, focus::POPUP)
        }
        o.emit(popup::HIDE, &[]);
        o.announce(popup::OPENED);
    }
    if state.desired.get() != visible || o.is_destroyed() {
        return;
    }
    let weak = o.downgrade();
    let finish = move || {
        if let Some(o) = weak.upgrade()
            && is_open(&o) == visible
        {
            if o.is_class(&DRAWER) {
                o.set(drawer::POSITION, i32::from(visible))
            }
            if visible {
                o.set(popup::OPENED, true)
            } else {
                leave_stack(&o);
                give_back(&o);
                set_shown(&o, None);
            }
            o.emit(if visible { popup::OPEN } else { popup::CLOSED }, &[])
        }
    };
    if let Some(t) = o.obj(if visible { popup::ENTER } else { popup::EXIT }) {
        let dest = Point::new(o.num(i::X), o.num(i::Y));
        dux_quick::view_transition::run(&t, o, 0, dest, &[], finish);
    } else {
        finish()
    }
}

fn about_to_show(o: &Obj) {
    let stack = o.engine().provided_or(Open::default);
    stack.0.borrow_mut().retain(|w| !w.is(o));
    stack.0.borrow_mut().push(o.downgrade());
    place(o);
    o.emit(popup::SHOW, &[]);
    if is_open(o) {
        o.set_quiet(popup::OPENED, false)
    }
}

#[derive(Default)]
struct Open(RefCell<Vec<WeakObj>>);

fn leave_stack(o: &Obj) {
    if let Some(stack) = o.engine().provided::<Open>() {
        stack.0.borrow_mut().retain(|w| !w.is(o) && w.upgrade().is_some());
    }
}

/// Whether it has the focus, or would have it if the window were active.
fn has_focus(o: &Obj) -> bool {
    if o.flag(i::ACTIVE_FOCUS) {
        return true;
    }
    let Some(s) = scene::of(o).filter(|s| s.focus_item().is_none()) else { return false };
    let inner = std::iter::successors(focus::scoped_item(s.content()), focus::scoped_item).last();
    inner.is_some_and(|f| scene::is_within(&f, o))
}

/// A popup that stays open and was opened from within `o` gives the focus back to what `o` would have.
fn bequeath(o: &Obj, previous: &WeakObj) {
    let Some(s) = scene::of(o) else { return };
    for heir in open_in(&s).filter(|p| p != o && is_open(p)) {
        let had = &heir.state::<Popup>().unwrap().previous;
        if had.borrow().upgrade().is_some_and(|p| scene::is_within(&p, o)) {
            had.replace(previous.clone());
        }
    }
}

/// What had the focus before the popups around `previous` that are closing as well.
fn before_closing(mut previous: WeakObj) -> WeakObj {
    while let Some(old) = previous.upgrade()
        && let Some(s) = scene::of(&old)
        && let Some(around) = open_in(&s).find(|p| !is_open(p) && scene::is_within(&old, p))
    {
        let before = around.state::<Popup>().unwrap().previous.borrow().clone();
        // One that opened again before it had closed remembers something of its own.
        if before.upgrade().is_some_and(|p| scene::is_within(&p, &around)) {
            return WeakObj::default();
        }
        previous = before;
    }
    previous
}

/// Gives the focus to what had it before.
fn give_back(o: &Obj) {
    let state = o.state::<Popup>().unwrap();
    let previous = state.previous.take();
    if !state.gives_back.get() {
        bequeath(o, &previous);
    }
    let previous = before_closing(previous);
    if state.gives_back.take()
        && let Some(old) = previous.upgrade().filter(|old| old.flag(i::VISIBLE) && old.flag(i::ENABLED))
    {
        // What took the focus while the popup closed keeps it. A dialog opened from a fading menu then gives it back
        // to what the menu would have.
        if let Some(s) = scene::of(o)
            && s.focus_item().is_some_and(|taker| taker != *s.content() && !scene::is_within(&taker, o))
        {
            let dialog = open_in(&s).find(|p| is_open(p) && p.flag(i::ACTIVE_FOCUS) && !scene::is_within(&old, p));
            if let Some(next) = dialog {
                let successor = next.state::<Popup>().unwrap();
                if successor.previous.borrow().upgrade().is_none_or(|p| p == *s.content()) {
                    successor.previous.replace(previous);
                }
            }
            return;
        }
        focus::force(&old, focus::OTHER)
    }
}

fn intercept(s: &scene::Scene, event: &dux_scene::InputEvent) -> bool {
    use dux_quick::pointer::to_local;
    use dux_scene::{InputEvent as E, TouchPhase};
    let inside = |o: &Obj, point| item::contains(o, to_local(o, point));
    let (point, press) = match event {
        E::PointerPress { pos, .. } | E::Touch { pos, phase: TouchPhase::Begin, .. } => (*pos, true),
        E::PointerRelease { pos, .. } | E::Touch { pos, phase: TouchPhase::End, .. } => (*pos, false),
        E::Wheel { pos, .. } => {
            return open_in(s).find(|o| o.flag(popup::MODAL) || inside(o, *pos)).is_some_and(|o| !inside(&o, *pos));
        }
        _ => return false,
    };
    if let Some(first) = top(s) {
        if let Some(layer) = s.content().attached_if(&LAYER).and_then(|a| a.obj(holder::ITEM)) {
            layer.emit(if press { overlay::PRESSED } else { overlay::RELEASED }, &[]);
        }
        if let Some(a) = first.attached_if(&OVERLAY_ATT) {
            a.emit(if press { layer::PRESSED } else { layer::RELEASED }, &[]);
        }
    }
    let id = match event {
        E::Touch { id, .. } => *id,
        _ => 0,
    };
    // Without a modal one, only the left button and fingers close them.
    let by_other_button = matches!(event, E::PointerPress { button, .. } if *button != dux_scene::Button::LEFT);
    let ignores = by_other_button && !open_in(s).any(|o| o.flag(popup::MODAL));
    // One of them closes at most. A modal one holds the press back from all behind it.
    let mut closed = false;
    for o in open_in(s).collect::<Vec<_>>() {
        if o.is_destroyed() {
            continue;
        }
        let outside = &o.state::<Popup>().unwrap().outside_press;
        let began =
            if press || outside.get().is_some_and(|(pointer, _)| pointer == id) { outside.take() } else { None };
        if ignores || inside(&o, point) {
            return false;
        }
        let modal = o.flag(popup::MODAL);
        let mask = o.num(popup::POLICY) as u32 >> if press { 0 } else { 2 };
        let outside_parent = owner(&o).is_none_or(|p| !inside(&p, point));
        // A release only closes the popup if the same contact also began outside
        // the applicable boundary. A drag out of the popup stays with its sender.
        if press {
            outside.set(Some((id, outside_parent)))
        }
        let parent_ok = outside_parent && (press || began.is_some_and(|(_, parent)| parent));
        let applies = press || began.is_some();
        if !closed && is_open(&o) && applies && (mask & 1 != 0 || mask & 2 != 0 && parent_ok) {
            closed = true;
            dismiss(&o);
        }
        // Who has the press gets the release, wherever that is.
        if modal {
            return press;
        }
    }
    false
}

pub(crate) fn menu_key(o: &Obj, k: &dux_scene::KeyEvent) -> bool {
    if !k.pressed {
        return false;
    }
    let all = entries(o);
    let index = o.num(menu::CURRENT) as i32;
    let selectable = |m: &Obj| m.is_class(&MENU_ITEM) && m.flag(i::ENABLED) && item::wants_visible(m);
    match k.key {
        input::UP | input::DOWN if !all.is_empty() => {
            let step = if k.key == input::UP { -1 } else { 1 };
            let start = if index < 0 && step < 0 { 0 } else { index };
            let count = all.len() as i32;
            for j in 1..=count {
                let next = (start + j * step).rem_euclid(count);
                if selectable(&all[next as usize]) {
                    o.set(menu::CURRENT, next);
                    break;
                }
            }
            true
        }
        input::SPACE | input::RETURN | input::ENTER => {
            if let Some(m) = all.get(index as usize).filter(|m| selectable(m)) {
                crate::buttons::click(m, false)
            }
            true
        }
        _ => false,
    }
}

class! {
    ROLE "DialogButtonBoxAttached",mod role{
        state: |_|Rc::new(ButtonRole::default());
        props{
            OWNER "buttonBox":Ty::Object("DialogButtonBox"),flag::READONLY;
            ROLE "buttonRole":Ty::Int=>Def::Num(-1.);
        }
    }
}
#[derive(Default)]
struct ButtonRole {
    seen: Cell<bool>,
    /// Its width was set, by other than the box.
    wide: Cell<bool>,
}
impl Native for ButtonRole {}
fn role_for(k: i32) -> i32 {
    match k {
        16384 | 32768 => 5,
        65536 | 131072 => 6,
        262144 | 2097152 | 4194304 => 1,
        8388608 => 2,
        16777216 => 4,
        33554432 => 8,
        67108864 | 134217728 => 7,
        _ => 0,
    }
}
/// The order in which each platform has the roles of buttons.
fn roles_in_order(layout: i32) -> [i32; 9] {
    let [accept, reject, destructive, action, help, yes, no, reset, apply] = [0, 1, 2, 3, 4, 5, 6, 7, 8];
    match layout {
        0 => [reset, yes, accept, destructive, no, action, reject, apply, help],
        1 => [help, reset, apply, action, destructive, reject, accept, no, yes],
        3 => [help, reset, action, apply, destructive, reject, accept, no, yes],
        4 => [help, reset, apply, action, reject, no, destructive, accept, yes],
        _ => [help, reset, yes, no, action, accept, apply, destructive, reject],
    }
}

fn focus_current(o: &Obj) {
    if let Some(b) = o.obj(container::ITEM) {
        focus::set(&b, true, focus::OTHER)
    }
}

/// Left and Right go from button to button.
pub(crate) fn box_key(o: &Obj, forward: bool) -> bool {
    let before = o.num(container::CURRENT);
    crate::navigation::advance(o, if forward { 1 } else { -1 });
    if o.num(container::CURRENT) == before {
        return false;
    }
    focus_current(o);
    true
}

const LEFT: i32 = 1;
const RIGHT: i32 = 2;
const ACROSS: i32 = 0x1f;
const TOP: i32 = 0x20;
const BOTTOM: i32 = 0x40;

fn buttons_and_gaps(o: &Obj) -> (Vec<Obj>, f64) {
    let buttons = crate::navigation::items(o);
    let gaps = buttons.len().saturating_sub(1) as f64 * o.num(c::SPACING);
    (buttons, gaps)
}

/// Its document or the code that made it says how wide it is.
fn has_own_width(button: &Obj) -> bool {
    button.attached_if(&ROLE).is_some_and(|a| a.state::<ButtonRole>().unwrap().wide.get())
}

/// The Basic style puts a button that is alone at the right, over half of the box.
fn is_lone_in_basic(o: &Obj, buttons: &[Obj]) -> bool {
    buttons.len() == 1 && crate::style::of(o) == crate::Style::Basic
}

pub(crate) fn buttons_size(o: &Obj) -> (f64, f64) {
    let (buttons, gaps) = buttons_and_gaps(o);
    let widths = buttons.iter().map(|p| p.num(i::IMPLICIT_WIDTH));
    let width =
        if o.num(box_props::ALIGNMENT) == 0. { widths.fold(0., f64::max) * buttons.len() as f64 } else { widths.sum() };
    let width = if is_lone_in_basic(o, &buttons) { width * 2. } else { width };
    (width + gaps, buttons.iter().map(|p| p.num(i::IMPLICIT_HEIGHT)).fold(0., f64::max))
}

/// Buttons share the room, unless the box is aligned: they are as wide as they like then.
pub(crate) fn arrange(o: &Obj) {
    let Some(content) = o.obj(c::CONTENT) else { return };
    let n = |s: Slot| o.num(s);
    let (buttons, gaps) = buttons_and_gaps(o);
    let height = buttons_size(o).1;
    let lone = is_lone_in_basic(o, &buttons) && o.obj(box_props::DELEGATE).is_none();
    let align = n(box_props::ALIGNMENT) as i32;
    let room = Rect::new(n(c::LEFT), n(c::TOP), n(c::AVAILABLE_W), n(c::AVAILABLE_H));
    let mut x = 0.;
    for p in &buttons {
        let wide = match align {
            _ if has_own_width(p) => p.num(i::WIDTH),
            _ if lone && p.attached_if(&BUTTON_ID).is_some() => room.w / 2.,
            0 => (room.w - gaps) / buttons.len() as f64,
            _ => p.num(i::IMPLICIT_WIDTH),
        };
        item::set_position(p, Point::new(x, 0.));
        item::fit(p, wide, p.num(i::IMPLICIT_HEIGHT));
        x += wide + n(c::SPACING);
    }
    if align == 0 {
        return item::set_geometry(&content, room);
    }
    let width = (x - n(c::SPACING)).max(0.);
    let (left, above) = ((room.w - width).max(0.), (room.h - height).max(0.));
    let x = match align & ACROSS {
        LEFT => 0.,
        RIGHT => left,
        _ => left / 2.,
    };
    let y = match align & !ACROSS {
        TOP => 0.,
        BOTTOM => above,
        _ => above / 2.,
    };
    item::set_geometry(&content, Rect::new(room.x + x, room.y + y, width, height))
}

#[derive(Default)]
struct Buttons {
    busy: Cell<bool>,
    /// The alignment it was given for being alone.
    lone: Cell<i32>,
}
impl Buttons {
    /// `renewed`: with other standard buttons than before.
    fn sync(&self, o: &Obj, renewed: bool) {
        let Value::List(data) = o.get(pane::DATA) else { return };
        if self.busy.replace(true) {
            return;
        }
        let mut buttons = vec![];
        for p in data.to_vec() {
            if !p.is_class(&ABSTRACT) {
                continue;
            }
            if p.attached_if(&BUTTON_ID).is_some() {
                item::set_parent_item(&p, None);
                p.attached(&ROLE).set(role::OWNER, Value::Null);
            } else {
                buttons.push(p)
            }
        }
        for bit in 10..=27 {
            if let Some(b) = standard(o, 1 << bit).as_object() {
                buttons.push(b)
            }
        }
        for p in &buttons {
            item::set_parent_item(p, o.obj(c::CONTENT).as_ref())
        }
        let was_standard = |p: &Obj| p.attached_if(&BUTTON_ID).is_some();
        let current = o.obj(container::ITEM).or_else(|| data.get(0)).filter(|p| !renewed || !was_standard(p));
        let order = roles_in_order(o.num(box_props::LAYOUT) as i32);
        buttons.sort_by_key(|p| {
            order.iter().position(|r| *r == p.attached(&ROLE).num(role::ROLE) as i32).unwrap_or(order.len())
        });
        for p in &buttons {
            let a = p.attached(&ROLE);
            a.set(role::OWNER, o.clone());
            let known = a.state::<ButtonRole>().unwrap();
            if !known.seen.replace(true) {
                known.wide.set(item::has_width(p));
                for s in [i::IMPLICIT_WIDTH, i::IMPLICIT_HEIGHT] {
                    p.on(item::changed(s), |p, _| {
                        if let Some(o) = p.attached(&ROLE).obj(role::OWNER) {
                            crate::control::refresh(&o)
                        }
                    });
                }
                p.on(b::CLICKED, |p, _| {
                    let a = p.attached(&ROLE);
                    let Some(o) = a.obj(role::OWNER) else { return };
                    o.emit(box_props::CLICKED, &[p.clone().into()]);
                    let signal = match a.num(role::ROLE) as i32 {
                        0 | 5 => box_props::ACCEPTED,
                        1 | 6 => box_props::REJECTED,
                        2 => box_props::DISCARDED,
                        4 => box_props::HELP,
                        7 => box_props::RESET,
                        8 => box_props::APPLIED,
                        _ => return,
                    };
                    o.emit(signal, &[]);
                });
            }
        }
        if o.num(box_props::ALIGNMENT) as i32 == self.lone.get() && crate::style::of(o) == crate::Style::Basic {
            self.lone.set(if is_lone_in_basic(o, &buttons) { RIGHT } else { 0 });
            o.set(box_props::ALIGNMENT, self.lone.get())
        }
        let accepts = buttons.iter().position(|p| p.attached(&ROLE).num(role::ROLE) == 0.);
        let at = accepts.or_else(|| buttons.iter().position(|p| Some(p) == current.as_ref()));
        data.edit(|v| *v = buttons.into());
        o.list_changed(pane::DATA);
        o.set(container::CURRENT, at.map_or(-1, |at| at as i32));
        if accepts.is_some() {
            focus_current(o)
        }
        self.busy.set(false);
        crate::control::refresh(o)
    }
}

impl Native for Buttons {
    fn begin(&self, o: &Obj) {
        if on_mac(o) && crate::style::of(o) != crate::Style::Material {
            o.set(box_props::LAYOUT, 1)
        }
    }
    fn complete(&self, o: &Obj) {
        self.sync(o, true)
    }
    fn changed(&self, o: &Obj, s: Slot, _: &Value) {
        if o.is_complete() && matches!(s, box_props::BUTTONS | box_props::LAYOUT) {
            self.sync(o, s == box_props::BUTTONS)
        }
        if o.is_complete() && s == box_props::DELEGATE {
            for p in entries(o).iter().filter(|p| p.attached_if(&BUTTON_ID).is_some()) {
                remove(o, p);
                p.set_parent(None);
                p.destroy_later()
            }
            self.sync(o, true)
        }
        if o.is_complete() && s == box_props::ALIGNMENT {
            crate::control::refresh(o)
        }
        if s == box_props::STANDARD {
            o.set(box_props::DEFAULT, standard(o, o.num(s) as i32))
        }
    }
    fn list_changed(&self, o: &Obj, s: Slot) {
        if s == pane::DATA && o.is_complete() {
            self.sync(o, false)
        }
    }
}

class! {
    pub(crate) BAR "MenuBar":crate::navigation::CONTAINER,mod bar{
        state: |_|Rc::new(MenuBar);
        props{
            DELEGATE "delegate":Ty::Component;
            MENUS "menus":Ty::List("Menu");
        }
        methods{
            "menuAt"=>|o,a|Ok(Value::object(menu_at(o,number(a,0))));
            "addMenu"=>|o,a|{append(o,usize::MAX,a.first());done()};
            "insertMenu"=>|o,a|{append(o,index_at(a,0).unwrap_or(usize::MAX),a.get(1));done()};
            "removeMenu"=>|o,a|{if let Some(m)=a.first().and_then(Value::as_object){take(o,&m)} done()};
            "takeMenu"=>|o,a|{let m=menu_at(o,number(a,0));if let Some(m)=&m{take(o,m)}Ok(Value::object(m))};
        }
    }
}
class! {
    pub(crate) BAR_ITEM "MenuBarItem":ABSTRACT,mod bar_item{
        props{
            BAR "menuBar":Ty::Object("MenuBar"),flag::READONLY;
            MENU "menu":Ty::Object("Menu");
            HIGHLIGHT "highlighted":Ty::Bool;
        }
        signals{TRIGGER "triggered";}
    }
}
fn menu_at(o: &Obj, i: f64) -> Option<Obj> {
    if let Value::List(m) = o.get(bar::MENUS)
        && i >= 0.
    {
        m.get(i as usize)
    } else {
        None
    }
}
fn append(o: &Obj, at: usize, value: Option<&Value>) {
    let Some(m) = value.and_then(Value::as_object).filter(|m| m.is_class(&MENU)) else { return };
    let Value::List(list) = o.get(bar::MENUS) else { return };
    if list.to_vec().contains(&m) {
        return;
    }
    let p = child(o, &BAR_ITEM);
    p.set(bar_item::BAR, o.clone());
    p.set(bar_item::MENU, m.clone());
    p.set(b::TEXT, m.get(menu::TITLE));
    let weak = p.downgrade();
    m.on(dux_engine::SigId::changed(menu::TITLE), move |m, _| {
        if let Some(p) = weak.upgrade() {
            p.set(b::TEXT, m.get(menu::TITLE))
        }
    });
    item::set_parent_item(&m, Some(&p));
    m.set(popup::Y, p.num(i::HEIGHT));
    p.on(b::CLICKED, |p, _| {
        p.emit(bar_item::TRIGGER, &[]);
        if let Some(m) = p.obj(bar_item::MENU) {
            show(&m, !m.flag(popup::OPENED))
        }
    });
    list.edit(|v| v.insert(at.min(v.len()), m));
    o.list_changed(bar::MENUS);
    crate::navigation::insert(o, at, Some(&p.into()));
    position_bar(o)
}
fn position_bar(o: &Obj) {
    let mut x = 0.;
    for m in entries(o).iter().filter(|m| m.is_class(&BAR_ITEM)) {
        m.set(i::X, x);
        x += m.num(i::WIDTH) + o.num(c::SPACING);
    }
}
fn take(o: &Obj, m: &Obj) {
    if let Value::List(list) = o.get(bar::MENUS)
        && let Some(p) =
            entries(o).into_iter().find(|p| p.is_class(&BAR_ITEM) && p.obj(bar_item::MENU).as_ref() == Some(m))
    {
        show(m, false);
        item::set_parent_item(m, None);
        list.edit(|v| v.retain(|p| p != m));
        o.list_changed(bar::MENUS);
        remove(o, &p);
        p.destroy_later();
        position_bar(o);
    }
}
struct MenuBar;
impl Native for MenuBar {
    fn complete(&self, o: &Obj) {
        let menus = entries(o);
        for m in menus.iter().filter(|m| m.is_class(&MENU)) {
            remove(o, m);
            append(o, usize::MAX, Some(&m.clone().into()))
        }
    }
}

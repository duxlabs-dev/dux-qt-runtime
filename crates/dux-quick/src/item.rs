//! `Item`: geometry, the tree of visual parents, visibility, and the display list each item keeps.

use smallvec::SmallVec;
use std::cell::{Cell, OnceCell, RefCell};
use std::rc::Rc;

use dux_engine::{Ends, Error, Late, Obj, ObjList, Ready, SigId, Slot, Value, WeakObj, builtin, class, lists_changed};
use dux_scene::{Affine, Clip, Cmd, DisplayList, Point, Rect};

use crate::anchor_lines::{self, ANCHORS, Edge};
use crate::focus;
use crate::projection::Projection;
use crate::reach;
use crate::scene::{self, Station};
use crate::transform;

type R = Result<Value, Error>;

class! {
    pub ITEM "Item": dux_engine::builtin::QT_OBJECT, mod item {
        state: |_| Rc::new(ItemState::default());
        filters: ItemState;
        default: "data";
        props {
            PARENT "parent": Ty::Object("Item"), flag::FINAL => Def::Zero;
            DATA "data": Ty::List(""), flag::COMPUTED | flag::VIRTUAL;
            RESOURCES "resources": Ty::List("");
            CHILDREN "children": Ty::List("Item");
            X "x": Ty::Real, flag::BINDABLE | flag::FINAL;
            Y "y": Ty::Real, flag::BINDABLE | flag::FINAL;
            Z "z": Ty::Real, flag::FINAL;
            WIDTH "width": Ty::Real, flag::RESET | flag::BINDABLE | flag::FINAL;
            HEIGHT "height": Ty::Real, flag::RESET | flag::BINDABLE | flag::FINAL;
            OPACITY "opacity": Ty::Real, flag::FINAL => Def::Num(1.0);
            ENABLED "enabled": Ty::Bool, flag::VIRTUAL => Def::Bool(true);
            VISIBLE "visible": Ty::Bool, flag::FINAL => Def::Bool(true);
            PALETTE "palette": Ty::Group(&crate::palette::PALETTE), flag::RESET | flag::VIRTUAL;
            VISIBLE_CHILDREN "visibleChildren": Ty::List("Item"), flag::COMPUTED;
            STATES "states": Ty::List("State");
            TRANSITIONS "transitions": Ty::List("Transition");
            STATE "state": Ty::String;
            CHILDREN_RECT "childrenRect": Ty::Rect, flag::READONLY | flag::COMPUTED | flag::FINAL;
            ANCHOR_GROUP "anchors": Ty::Group(&ANCHORS), flag::READONLY | flag::CONSTANT | flag::INLINE_GROUP | flag::FINAL;
            LEFT "left": Ty::Edge, flag::READONLY | flag::CONSTANT | flag::COMPUTED | flag::FINAL;
            RIGHT "right": Ty::Edge, flag::READONLY | flag::CONSTANT | flag::COMPUTED | flag::FINAL;
            HORIZONTAL_CENTER "horizontalCenter": Ty::Edge, flag::READONLY | flag::CONSTANT | flag::COMPUTED | flag::FINAL;
            TOP "top": Ty::Edge, flag::READONLY | flag::CONSTANT | flag::COMPUTED | flag::FINAL;
            BOTTOM "bottom": Ty::Edge, flag::READONLY | flag::CONSTANT | flag::COMPUTED | flag::FINAL;
            VERTICAL_CENTER "verticalCenter": Ty::Edge, flag::READONLY | flag::CONSTANT | flag::COMPUTED | flag::FINAL;
            BASELINE "baseline": Ty::Edge, flag::READONLY | flag::CONSTANT | flag::COMPUTED | flag::FINAL;
            BASELINE_OFFSET "baselineOffset": Ty::Real, flag::RESET | flag::VIRTUAL;
            CLIP "clip": Ty::Bool;
            FOCUS "focus": Ty::Bool, flag::FINAL;
            ACTIVE_FOCUS "activeFocus": Ty::Bool, flag::READONLY | flag::FINAL;
            ACTIVE_FOCUS_ON_TAB "activeFocusOnTab": Ty::Bool, flag::FINAL;
            FOCUS_POLICY "focusPolicy": Ty::Enum(""), flag::VIRTUAL;
            ROTATION "rotation": Ty::Real, flag::VIRTUAL;
            SCALE "scale": Ty::Real => Def::Num(1.0);
            TRANSFORM_ORIGIN "transformOrigin": Ty::Enum("TransformOrigin") => Def::Num(4.0);
            TRANSFORM_ORIGIN_POINT "transformOriginPoint": Ty::Point, flag::READONLY | flag::COMPUTED;
            TRANSFORM "transform": Ty::List("Transform"), flag::FINAL;
            SMOOTH "smooth": Ty::Bool => Def::Bool(true);
            ANTIALIASING "antialiasing": Ty::Bool, flag::RESET;
            IMPLICIT_WIDTH "implicitWidth": Ty::Real, flag::VIRTUAL;
            IMPLICIT_HEIGHT "implicitHeight": Ty::Real, flag::VIRTUAL;
            CONTAINMENT_MASK "containmentMask": Ty::Object("");
            // A hint for how to batch, which changes nothing that is seen.
            MUTABILITY_GROUP "mutabilityGroup": Ty::Enum("MutabilityGroup");
            LAYER "layer": Ty::Group(&LAYER), flag::READONLY | flag::CONSTANT | flag::FINAL;
        }
        signals {
            WINDOW_CHANGED "windowChanged"("window");
        }
        methods {
            "mapToItem(const QQuickItem*,double,double,double,double)(const QQuickItem*,QRectF)(const QQuickItem*,double,double)(const QQuickItem*,QPointF)" => |o, a| map_method(o, a, true);
            "mapFromItem(const QQuickItem*,double,double,double,double)(const QQuickItem*,QRectF)(const QQuickItem*,double,double)(const QQuickItem*,QPointF)" => |o, a| map_method(o, a, false);
            "mapToGlobal(QPointF)(double,double)" => |o, a| map_global(o, a, true);
            "mapFromGlobal(QPointF)(double,double)" => |o, a| map_global(o, a, false);
            "grabToImage(QJSValue)(QJSValue,QSize)" => crate::grab::method;
            "contains(QPointF)" => |o, a| Ok(Value::Bool(point_arg(a).is_some_and(|(p, _)| contains(o, p))));
            "childAt(double,double)" => child_at;
            "ensurePolished()" => |o, _| { crate::polish::ensure(o); Ok(Value::Undefined) };
            // What changes is drawn anyway.
            "update()" => |_, _| Ok(Value::Undefined);
            "polish" => |o, _| { crate::polish::request(o); Ok(Value::Undefined) };
            "forceActiveFocus(Qt::FocusReason)()" => focus::force_method;
            "nextItemInFocusChain()(bool)" => focus::next_method;
        }
        enums {
            "TransformOrigin" {
                TopLeft = 0, Top = 1, TopRight = 2, Left = 3, Center = 4, Right = 5, BottomLeft = 6, Bottom = 7,
                BottomRight = 8
            }
            "Flags" {
                ItemClipsChildrenToShape = 1, ItemAcceptsInputMethod = 2, ItemIsFocusScope = 4, ItemHasContents = 8,
                ItemAcceptsDrops = 16, ItemIsViewport = 32, ItemObservesViewport = 64
            }
            "ItemChange" {
                ItemChildAddedChange = 0, ItemChildRemovedChange = 1, ItemSceneChange = 2, ItemVisibleHasChanged = 3,
                ItemParentHasChanged = 4, ItemOpacityHasChanged = 5, ItemActiveFocusHasChanged = 6,
                ItemRotationHasChanged = 7, ItemAntialiasingHasChanged = 8, ItemDevicePixelRatioHasChanged = 9,
                ItemEnabledHasChanged = 10, ItemScaleHasChanged = 11, ItemTransformHasChanged = 12
            }
            "MutabilityGroup" {
                AutoMutabilityGroup = 0, StaticMutabilityGroup = 1, ModerateMutabilityGroup = 8,
                DynamicMutabilityGroup = 15
            }
        }
    }
}

class! {
    /// Draws an item and its children through a texture.
    pub LAYER "QQuickItemLayer", mod layer {
        kind: Kind::Abstract("");
        state: |_| Rc::new(crate::texture::Layer::default());
        props {
            ENABLED "enabled": Ty::Bool, flag::FINAL;
            TEXTURE_SIZE "textureSize": Ty::IntSize, flag::FINAL;
            SOURCE_RECT "sourceRect": Ty::Rect, flag::FINAL;
            MIPMAP "mipmap": Ty::Bool, flag::FINAL;
            SMOOTH "smooth": Ty::Bool, flag::FINAL;
            LIVE "live": Ty::Bool, flag::FINAL => Def::Bool(true);
            WRAP_MODE "wrapMode": Ty::Enum("WrapMode"), flag::FINAL;
            FORMAT "format": Ty::Enum("Format"), flag::FINAL => Def::Num(1.0);
            SAMPLER_NAME "samplerName": Ty::String, flag::FINAL => Def::Str("source");
            EFFECT "effect": Ty::Component, flag::FINAL;
            TEXTURE_MIRRORING "textureMirroring": Ty::Enum("TextureMirroring"), flag::FINAL => Def::Num(2.0);
            SAMPLES "samples": Ty::Int, flag::FINAL;
        }
        notify {
            "nameChanged" => "samplerName";
            "sizeChanged" => "textureSize";
        }
    }
}

/// What a derived type adds to an item. Stateless: the state is the object's.
pub trait Visual {
    /// Local node ids and item coordinates, parents first.
    fn accessibility(&self, _item: &Obj) -> Option<dux_scene::AccessTree> {
        None
    }
    fn access_action(&self, _item: &Obj, _node: u64, _action: &dux_scene::AccessAction) {}

    /// What the item itself draws, in its own coordinates, between the children below and above it.
    fn paint(&self, item: &Obj, list: &mut DisplayList) {
        let _ = (item, list);
    }
    /// Replaces the drawing of the children, for items that show others: an effect, a shader source.
    fn wrap(&self, item: &Obj, tree: DisplayList) -> DisplayList {
        let _ = item;
        tree
    }
    /// Lays out the item's contents, before the next frame after [`crate::polish::request`].
    fn polish(&self, item: &Obj) {
        let _ = item;
    }
    /// Its layout goes the other way now.
    fn mirrored(&self, item: &Obj) {
        let _ = item;
    }
    fn contains(&self, item: &Obj, point: Point) -> bool {
        local_rect(item).contains(point)
    }
    /// As [`Self::contains`] for the clip, which also has the points on its right and lower edge.
    fn touches(&self, item: &Obj, point: Point) -> bool {
        if self.is_odd() { self.contains(item, point) } else { local_rect(item).reaches(point) }
    }
    /// Whether that may be so outside of the item's rectangle.
    fn is_odd(&self) -> bool {
        false
    }
    /// The clip for `clip: true`.
    fn clip(&self, item: &Obj) -> Clip {
        Clip { rect: local_rect(item), radii: [0.0; 4] }
    }
}

/// What other items learn of one, before its own signals.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Change {
    /// With the geometry before.
    Geometry(Rect),
    /// Its scale, its rotation or a transform.
    Transform,
    ImplicitWidth,
    ImplicitHeight,
    Visible,
    Opacity,
    /// Its place among its siblings. A new `z` leaves that as it is.
    Order,
    Children,
    Parent,
    Baseline,
    /// It is in another scene now, or in none.
    Scene,
    /// The item is about to go.
    Destroyed,
}

// Native dependencies keep their place among application watchers, including
// when a callback removes another during dispatch. No captured closure for them.
#[derive(Clone)]
pub(crate) enum Watch {
    Callback(Rc<dyn Fn(&Obj, Change)>),
    Anchors(WeakObj, u8),
    Placed(WeakObj),
    Children,
    Window(WeakObj),
    Screen(WeakObj),
    Loader(WeakObj),
    /// `sized`: its size counts, not only what it would like.
    Part {
        slot: u32,
        owner: WeakObj,
        refresh: fn(&Obj, Change),
        sized: bool,
    },
}

impl Watch {
    fn interested(&self, change: Change, axis: u8) -> bool {
        match self {
            Self::Callback(_) => true,
            Self::Loader(_) => matches!(
                change,
                Change::Geometry(_) | Change::ImplicitWidth | Change::ImplicitHeight | Change::Destroyed
            ),
            Self::Part { sized, .. } => match change {
                Change::ImplicitWidth | Change::ImplicitHeight | Change::Visible | Change::Children => true,
                Change::Geometry(_) => *sized,
                _ => false,
            },
            Self::Anchors(_, axes) => {
                axes & axis != 0 && matches!(change, Change::Geometry(_) | Change::Destroyed | Change::Baseline)
            }
            Self::Placed(_) => matches!(change, Change::Geometry(_) | Change::Visible | Change::Order),
            Self::Children => change == Change::Children,
            Self::Window(_) | Self::Screen(_) => change == Change::Scene,
        }
    }

    fn run(self, o: &Obj, c: Change) {
        match self {
            Self::Callback(f) => f(o, c),
            Self::Loader(w) => crate::loader::content_changed(&w, c),
            Self::Part { slot, owner, refresh, .. } => {
                if let Some(parent) = owner.upgrade()
                    && !parent.is_ending()
                    && parent.obj(slot as Slot).as_ref() == Some(o)
                {
                    refresh(&parent, c);
                }
            }
            Self::Anchors(a, _) => anchor_lines::target_changed(&a, o, c),
            Self::Placed(parent) => crate::positioners::child_changed(&parent, o, c),
            Self::Children => crate::positioners::dirty(o),
            Self::Window(w) => crate::window::scene_changed(&w, o),
            Self::Screen(w) => crate::screens::scene_changed(&w),
        }
    }
}

/// What came of a write to `visible`, for [`show`].
#[derive(Clone, Copy, Default, PartialEq)]
enum Shown {
    #[default]
    Unasked,
    Asked,
    Changed,
    /// And with it that of a child.
    WithChildren,
}

/// Whether an item gains or loses many children at once, for [`together`].
#[derive(Clone, Copy, Default, PartialEq)]
enum Many {
    #[default]
    No,
    Yes,
    /// And `visibleChildren` has changed by now.
    Changed,
}

pub struct ItemState {
    // Non-owning edge for native tree walks. The parent slot retains the object.
    visual_parent: RefCell<WeakObj>,
    inherited: Cell<u8>,
    // Only the four final, bindable geometry properties. Their native reads
    // see the current value even while initial bindings are still pending.
    bounds: Cell<Rect>,
    /// What `visible` and `enabled` were set to. The properties hold what results with the parents.
    visible: Cell<bool>,
    enabled: Cell<bool>,
    /// Set by someone, rather than following the implicit size.
    sized: Cell<(bool, bool)>,
    /// `store` is writing the implicit size to the size.
    implicit: Cell<bool>,
    /// It leaves for good: of the items in it only those that someone listens to are told.
    leaving: Cell<bool>,
    /// The last change of its parent has put it among that one's children.
    joined: Cell<bool>,
    /// `show` is writing `visible`, which went through the filter already.
    showing: Cell<bool>,
    shown: Cell<Shown>,
    many: Cell<Many>,
    watchers: RefCell<SmallVec<[(u64, Watch); 1]>>,
    /// Low bit for this item, then the number of children with pending polish.
    pub(crate) unpolished: Cell<u32>,
    pending_anchors: Cell<bool>,
    pub(crate) anchors: OnceCell<Box<anchor_lines::AnchorState>>,
    visual: Cell<Option<&'static dyn Visual>>,
    baseline: Cell<f64>,
    observers: OnceCell<Box<Observers>>,
    content: RefCell<Option<Rc<DisplayList>>>,
    tree: RefCell<Option<CachedTree>>,
    pub(crate) hidden: Cell<u32>,
    pub(crate) culled: Cell<u32>,
    /// Once of that because no view gave it a place yet. Several can wait for a row of the same DelegateModel.
    unplaced: Cell<bool>,
    notified: Cell<u64>,
    pub(crate) reach: RefCell<Option<Box<reach::Kept>>>,
    building: Cell<bool>,
    invalidated: Cell<bool>,
    // Every item belongs to a scene, but only input participants need
    // grab, handler and focus storage.
    pub(crate) scene: RefCell<scene::WeakScene>,
    pub(crate) focus_scope: Cell<bool>,
    pub(crate) station: OnceCell<Box<Station>>,
    /// The property that says where the item belongs, when it isn't shown there: a popup is shown in the overlay.
    belongs: Cell<Option<u16>>,
    /// Of the item that had this state before.
    spare: Spare,
}

/// Boxes for what most items of a row need, but not every item.
#[derive(Default)]
struct Spare {
    anchors: Cell<Option<Box<anchor_lines::AnchorState>>>,
    station: Cell<Option<Box<Station>>>,
}

struct CachedTree {
    list: Rc<DisplayList>,
    // A few branches changed below us, as when the pointer goes from one button
    // to the next, or a few children moved. Keep the commands around them,
    // including the placements of all their siblings.
    relink: Option<Box<Relinks>>,
}

type Relinks = SmallVec<[Relink; CachedTree::BRANCHES]>;

struct Relink {
    child: WeakObj,
    index: usize,
    /// It is elsewhere, or more or less opaque.
    placed: bool,
}

impl CachedTree {
    fn is_whole(&self) -> bool {
        self.relink.as_ref().is_none_or(|r| r.is_empty())
    }

    /// Looking for more than these takes longer than a new list.
    const BRANCHES: usize = 4;

    fn relinked(mut self, child: WeakObj, old: &Rc<DisplayList>, placed: bool) -> Option<Self> {
        // Layers and visual wrappers may embed a different list.
        // Leave those to the ordinary drawing path.
        let index =
            self.list.cmds.iter().position(|cmd| matches!(cmd, Cmd::Child { list, .. } if Rc::ptr_eq(list, old)))?;
        let relink = self.relink.get_or_insert_default();
        if let Some(r) = relink.iter_mut().find(|r| r.index == index) {
            r.placed |= placed
        } else if relink.len() == Self::BRANCHES {
            return None;
        } else {
            relink.push(Relink { child, index, placed })
        }
        Some(self)
    }
}

#[derive(Default)]
struct Observers {
    tilt: RefCell<Option<Box<crate::texture::Capture>>>,
    children_box: RefCell<Option<ChildrenBox>>,
    consumers: RefCell<Vec<WeakObj>>,
    hidden_with_row: RefCell<Vec<WeakObj>>,
    /// Told when something in a tree without a parent needs drawing: the window's content item has one.
    root: OnceCell<Rc<dyn Fn()>>,
}

impl ItemState {
    pub(crate) fn anchors(&self, complete: bool) -> &anchor_lines::AnchorState {
        self.anchors.get_or_init(|| {
            let anchors = self.spare.anchors.take().unwrap_or_default();
            anchors.starts(complete);
            anchors
        })
    }

    pub(crate) fn station(&self) -> &Station {
        self.station.get_or_init(|| self.spare.station.take().unwrap_or_default())
    }

    fn observers(&self) -> &Observers {
        self.observers.get_or_init(Box::default)
    }

    pub(crate) fn consumers(&self) -> &RefCell<Vec<WeakObj>> {
        &self.observers().consumers
    }
}

impl Default for ItemState {
    fn default() -> Self {
        Self {
            visual_parent: RefCell::default(),
            inherited: Cell::default(),
            bounds: Cell::default(),
            visible: Cell::new(true),
            enabled: Cell::new(true),
            sized: Cell::default(),
            implicit: Cell::default(),
            leaving: Cell::default(),
            joined: Cell::default(),
            showing: Cell::default(),
            shown: Cell::default(),
            many: Cell::default(),
            watchers: RefCell::default(),
            unpolished: Cell::default(),
            pending_anchors: Cell::default(),
            anchors: OnceCell::new(),
            visual: Cell::default(),
            baseline: Cell::default(),
            observers: OnceCell::new(),
            content: RefCell::default(),
            tree: RefCell::default(),
            hidden: Cell::default(),
            culled: Cell::default(),
            unplaced: Cell::default(),
            notified: Cell::default(),
            reach: RefCell::default(),
            building: Cell::default(),
            invalidated: Cell::default(),
            scene: RefCell::default(),
            focus_scope: Cell::new(false),
            station: OnceCell::new(),
            belongs: Cell::default(),
            spare: Spare::default(),
        }
    }
}

pub(crate) fn defer_anchors(o: &Obj) {
    state(o).pending_anchors.set(true);
}

#[inline]
pub fn state(o: &Obj) -> &ItemState {
    o.base_state().expect("only items are asked for their item state")
}

pub fn is_item(o: &Obj) -> bool {
    o.is_class(&ITEM)
}

/// Gives a derived type's drawing to an item. For `Native::begin`.
pub fn set_visual(o: &Obj, v: &'static dyn Visual) {
    state(o).visual.set(Some(v));
}

pub(crate) fn visual(o: &Obj) -> Option<&'static dyn Visual> {
    state(o).visual.get()
}

pub fn parent_item(o: &Obj) -> Option<Obj> {
    // Tree walks during construction follow the actual tree. A pending
    // parent binding can still depend on ids or required initial properties.
    o.base_state::<ItemState>()?.parent()
}

pub(crate) const PALETTE_USED: u8 = 1;
pub(crate) const MIRROR_RESET: u8 = 2;
const FONT_USED: u8 = 4;
/// Something in it was once under the pointer or had a point.
pub(crate) const POINTED: u8 = 8;
/// Something in it, or the item itself, once had `focus`.
pub(crate) const FOCUS_USED: u8 = 16;

/// An item whose font depends on what is around it. The items it is in tell [`FontsMoved`] when they get another place.
pub fn inherits_font(o: &Obj) {
    mark_path(Some(o.clone()), FONT_USED)
}

/// Provided to the engine by who has such items: called with the one that moved to another window, or is still being
/// made. As in Qt, a move within the window changes nothing for what is in it.
pub struct FontsMoved(pub fn(&Obj));

/// Whether [`inherits_font`] was called for it or for something in it.
pub fn has_fonts(o: &Obj) -> bool {
    inherits(o, FONT_USED)
}

pub(crate) fn inherits(o: &Obj, bits: u8) -> bool {
    state(o).inherited.get() & bits != 0
}

// Only branches with materialized inherited properties need a walk.
// Old paths may remain marked when a child leaves.
pub(crate) fn mark_path(mut at: Option<Obj>, bits: u8) {
    while let Some(o) = at {
        let seen = &state(&o).inherited;
        if seen.get() & bits == bits {
            break;
        }
        seen.set(seen.get() | bits);
        at = parent_item(&o);
    }
}

/// Inheritance walks only affect children that have already joined the
/// tree. Later siblings inherit the current values when they join. Do not
/// create empty lists or start pending children bindings on these walks.
pub fn present_children(o: &Obj) -> SmallVec<[Obj; 4]> {
    if !o.has_list(item::CHILDREN) {
        return SmallVec::new();
    }
    snapshot(o)
}

// Release the list borrow before visiting any children. Most branches
// in a delegate fit on the stack, even during recursive scene changes.
fn snapshot(o: &Obj) -> SmallVec<[Obj; 4]> {
    if let Value::List(l) = o.get(item::CHILDREN) { l.view(|v| v.iter().cloned().collect()) } else { SmallVec::new() }
}

pub(crate) fn paint_order(o: &Obj) -> SmallVec<[Obj; 4]> {
    if o.is_complete() && !o.has_list(item::CHILDREN) {
        return SmallVec::new();
    }
    let mut c = snapshot(o);
    c.sort_by(|a, b| a.num(item::Z).total_cmp(&b.num(item::Z)));
    c
}

/// The one child of an item that has just one.
pub fn only_child(o: &Obj) -> Option<Obj> {
    let Value::List(l) = o.get(item::CHILDREN) else { return None };
    l.view(|all| if let [only] = all { Some(only.clone()) } else { None })
}

/// The first visible children, up to that many.
fn visible_children(o: &Obj, most: usize) -> Vec<Obj> {
    let Value::List(l) = o.get(item::CHILDREN) else { return Vec::new() };
    let found = l.view(|all| {
        let mut found = Vec::new();
        for c in all {
            if found.len() == most {
                break;
            }
            if c.settled_flag(item::VISIBLE)? {
                found.push(c.clone())
            }
        }
        Some(found)
    });
    // One that still waits to be told whether it is visible can run code.
    found.unwrap_or_else(|| l.to_vec().into_iter().filter(|c| c.stored_flag(item::VISIBLE)).collect())
}

static DATA: Late = Late {
    count: Some(|o| o.count(item::RESOURCES) + o.count(item::CHILDREN)),
    at: |o, i| {
        let list = |slot| if let Value::List(l) = o.get(slot) { Some(l) } else { None };
        let before = o.count(item::RESOURCES);
        if i < before { list(item::RESOURCES)?.get(i) } else { list(item::CHILDREN)?.get(i - before) }
    },
    ready: Some(Ready {
        count: |o| Some(o.ready_count(item::RESOURCES)? + o.ready_count(item::CHILDREN)?),
        last: |o| match o.ready_last(item::CHILDREN)? {
            None => o.ready_last(item::RESOURCES),
            last => Some(last),
        },
    }),
    all: |o| {
        let mut all = o.objects(item::RESOURCES);
        all.extend(children(o));
        all
    },
};

static VISIBLE: Late = Late {
    count: None,
    at: |o, i| visible_children(o, i + 1).into_iter().nth(i),
    ready: None,
    all: |o| visible_children(o, usize::MAX),
};

pub fn child_count(o: &Obj) -> usize {
    o.count(item::CHILDREN)
}

pub fn children(o: &Obj) -> Vec<Obj> {
    // A tree walk needn't allocate a list on every leaf. During construction
    // get() can still have a pending children binding to settle.
    if o.is_complete() && !o.has_list(item::CHILDREN) {
        return Vec::new();
    }
    if let Value::List(l) = o.get(item::CHILDREN) { l.to_vec() } else { Vec::new() }
}

/// Children from the lowest to the topmost.
pub fn stacked(o: &Obj) -> Vec<Obj> {
    paint_order(o).into_vec()
}

pub fn geometry(o: &Obj) -> Rect {
    let Some(s) = o.base_state::<ItemState>() else { return Rect::default() };
    let mut r = s.bounds.get();
    if r.x.is_nan() || r.y.is_nan() || r.w.is_nan() || r.h.is_nan() {
        if r.x.is_nan() {
            r.x = o.num(item::X);
        }
        if r.y.is_nan() {
            r.y = o.num(item::Y);
        }
        s.read_size(o, &mut r);
        s.bounds.set(r);
    }
    r
}

pub fn local_rect(o: &Obj) -> Rect {
    let Some(s) = o.base_state::<ItemState>() else { return Rect::default() };
    let mut r = s.bounds.get();
    if r.w.is_nan() || r.h.is_nan() {
        s.read_size(o, &mut r);
        s.bounds.set(r);
    }
    Rect::new(0., 0., r.w, r.h)
}

/// Notes whether one of the four paddings or margins has its own value or follows the one for all.
pub(crate) fn set_own(own: &Cell<[bool; 4]>, at: usize, on: bool) {
    let mut all = own.get();
    all[at] = on;
    own.set(all);
}

/// Moves and sizes an item in one step: everyone hears of the result, not of the steps.
pub fn set_geometry(o: &Obj, r: Rect) {
    write_geometry(o, &[(item::X, r.x), (item::Y, r.y), (item::WIDTH, r.w), (item::HEIGHT, r.h)]);
}

pub fn set_position(o: &Obj, p: Point) {
    write_geometry(o, &[(item::X, p.x), (item::Y, p.y)]);
}

pub fn set_size(o: &Obj, w: f64, h: f64) {
    write_geometry(o, &[(item::WIDTH, w), (item::HEIGHT, h)]);
}

fn write_geometry<const N: usize>(o: &Obj, to: &[(Slot, f64); N]) {
    let values = to.map(|(s, n)| (s, Value::Number(n)));
    o.set_together(&values);
}

pub fn has_width(o: &Obj) -> bool {
    state(o).sized.get().0
}

pub fn has_height(o: &Obj) -> bool {
    state(o).sized.get().1
}

/// The size an item would like. Its size follows unless something set it.
pub fn set_implicit_size(o: &Obj, w: f64, h: f64) {
    set_implicit(o, Some(w), Some(h))
}

/// Both sizes are there before anything is told of either.
pub fn set_implicit(o: &Obj, w: Option<f64>, h: Option<f64>) {
    let s = state(o);
    let sized = s.sized.get();
    // One that stays as it was moves nothing.
    let news = |slot, v: Option<f64>| v.filter(|v| *v != o.num(slot));
    let all = [
        (item::WIDTH, news(item::IMPLICIT_WIDTH, w).filter(|_| !sized.0)),
        (item::HEIGHT, news(item::IMPLICIT_HEIGHT, h).filter(|_| !sized.1)),
        (item::IMPLICIT_WIDTH, w),
        (item::IMPLICIT_HEIGHT, h),
    ];
    let all: SmallVec<[_; 4]> = all.into_iter().filter_map(|(s, v)| Some((s, v?.into()))).collect();
    let before = s.implicit.replace(true);
    o.set_together(&all);
    s.implicit.set(before);
}

pub fn baseline(o: &Obj) -> f64 {
    state(o).baseline.get()
}

/// Calls `f` for changes of an item until [`unwatch`].
pub fn watch(o: &Obj, f: impl Fn(&Obj, Change) + 'static) -> u64 {
    observe(o, Watch::Callback(Rc::new(f)))
}

/// Refresh the owner's layout while this item is still its named part.
/// With `sized`, also when its size changes.
pub fn watch_part(part: &Obj, owner: &Obj, slot: Slot, sized: bool, refresh: fn(&Obj, Change)) {
    observe(part, Watch::Part { slot: slot as u32, owner: owner.downgrade(), refresh, sized });
}

pub(crate) fn observe(o: &Obj, watch: Watch) -> u64 {
    let id = o.engine().next_id();
    #[cfg(feature = "delegate-profile")]
    dux_engine::delegate_profile::count(|c| match &watch {
        Watch::Callback(_) => c.item_callbacks += 1,
        _ => c.item_dependencies += 1,
    });
    state(o).watchers.borrow_mut().push((id, watch));
    id
}

/// Each item's anchors watch another item once.
pub(crate) fn update_watch_axes(o: &Obj, anchored: &Obj, axes: u8) {
    for (_, watch) in state(o).watchers.borrow_mut().iter_mut() {
        if let Watch::Anchors(a, mask) = watch
            && a.is(anchored)
        {
            *mask = axes;
        }
    }
}

pub(crate) fn unwatch_anchors(o: &Obj, anchored: &Obj) {
    state(o).watchers.borrow_mut().retain(|(_, w)| !matches!(w, Watch::Anchors(a, _) if a.is(anchored)));
}

pub fn unwatch(o: &Obj, id: u64) {
    // Taken out first: dropping what a watcher holds may come back here.
    let gone = {
        let mut w = state(o).watchers.borrow_mut();
        w.iter().position(|(i, _)| *i == id).map(|i| w.remove(i))
    };
    drop(gone);
}

pub fn unwatch_all(watched: impl IntoIterator<Item = (WeakObj, u64)>) {
    for (item, id) in watched {
        if let Some(item) = item.upgrade() {
            unwatch(&item, id);
        }
    }
}

pub(crate) fn tell(o: &Obj, c: Change) {
    state(o).tell(o, c);
}

impl ItemState {
    fn tell(&self, o: &Obj, c: Change) {
        self.tell_axis(o, c, anchor_lines::BOTH);
    }

    fn tell_axis(&self, o: &Obj, c: Change, axis: u8) {
        let watchers = &self.watchers;
        let list: SmallVec<[_; 4]> = {
            let w = watchers.borrow();
            match w.as_slice() {
                [] => return,
                [(_, f)] => {
                    if f.interested(c, axis) {
                        let f = f.clone();
                        drop(w);
                        f.run(o, c);
                    }
                    return;
                }
                many => {
                    let mut interested = many.iter().filter(|(_, f)| f.interested(c, axis));
                    let Some(first) = interested.next() else { return };
                    let Some(second) = interested.next() else {
                        let f = first.1.clone();
                        drop(w);
                        f.run(o, c);
                        return;
                    };
                    let mut list = SmallVec::new();
                    list.push(first.clone());
                    list.push(second.clone());
                    list.extend(interested.cloned());
                    list
                }
            }
        };
        for (index, (id, f)) in list.into_iter().enumerate() {
            if index == 0 || watchers.borrow().iter().any(|(i, _)| *i == id) {
                f.run(o, c);
            }
        }
    }
}

// A worker will request the next frame. Leave this branch uncached until then.
pub(crate) fn incomplete(o: &Obj) {
    let mut at = Some(o.clone());
    while let Some(item) = at {
        let s = state(&item);
        if !s.building.get() {
            return;
        }
        s.invalidated.set(true);
        at = s.parent();
    }
    if let Some(scene) = crate::scene::of(o) {
        scene.0.incomplete.set(true);
    }
}

/// The item draws something else now.
pub fn update(o: &Obj) {
    let Some(s) = o.base_state::<ItemState>() else { return };
    s.content.take();
    s.invalidate(o, true, None);
}

// Many geometry and binding changes can share one walk up the same branch.
// A missing list alone cannot tell us this: invisible and newly attached items
// may never have drawn. Forget the shortcut whenever a consumer can see a new
// tree, including a partial tree built by a texture outside the scene's frame.
thread_local! {
    static REVISION: Cell<u64> = const { Cell::new(1) };
}

pub(crate) fn new_revision() {
    REVISION.set(REVISION.get().wrapping_add(1));
}

/// The item's tree changed in shape, not what the item itself draws.
pub fn restack(o: &Obj) {
    if let Some(s) = o.base_state::<ItemState>() {
        s.invalidate(o, false, None);
    }
}

/// Only the immediate parent records a child's placement. Ancestors can
/// replace its list without reading any of their children's properties.
pub(crate) fn placement(o: &Obj) {
    if let Some(s) = o.base_state::<ItemState>() {
        s.placement(o);
    }
}

impl ItemState {
    fn parent(&self) -> Option<Obj> {
        self.visual_parent.borrow().upgrade()
    }

    /// What an item shows stays, also once no script has it. Not a popup, which Qt lets go of even while it is open.
    fn stay(&self, o: &Obj) {
        o.keep_for(self.parent().filter(|_| self.belongs.get().is_none()).as_ref());
    }

    /// What is known of those around it may not be so any more.
    fn shown_or_hidden(&self, o: &Obj) {
        lists_changed();
        reach::moved(o);
        if let Some(p) = self.parent() {
            restack(&p);
        }
    }

    fn placement(&self, o: &Obj) {
        if let Some(p) = self.parent()
            && let Some(s) = p.base_state::<ItemState>()
        {
            s.invalidate(&p, true, Some((o, self)));
        } else if let Some(changed) = self.observers.get().and_then(|observers| observers.root.get()) {
            changed();
        }
    }

    /// `placed` is the child that is the reason.
    #[inline]
    fn invalidate(&self, o: &Obj, relink: bool, placed: Option<(&Obj, &ItemState)>) {
        // Most creation writes hit a branch with no list left.
        // Keep the walk and its temporary storage off this path.
        if self.notified.get() != REVISION.get() || self.tree.borrow().is_some() {
            invalidate_branch(o, relink, placed);
        }
    }
}

#[inline(never)]
fn invalidate_branch(o: &Obj, relink: bool, placed: Option<(&Obj, &ItemState)>) {
    // A child without a list isn't in ours, or we know already that it changes.
    let mut branch: Option<(WeakObj, Rc<DisplayList>, bool)> =
        placed.and_then(|(c, s)| Some((c.downgrade(), s.tree.borrow().as_ref()?.list.clone(), true)));
    let mut at = Some(o.clone());
    while let Some(o) = at {
        let Some(s) = o.base_state::<ItemState>() else { return };
        let revision = REVISION.get();
        let cached = s.tree.take();
        let below = branch.take();
        if relink && let Some(cache) = cached {
            branch = Some((o.downgrade(), cache.list.clone(), false));
            s.tree.replace(below.and_then(|(child, old, placed)| cache.relinked(child, &old, placed)));
        }
        if s.notified.replace(revision) == revision {
            // Our parent already knows this list will be replaced.
            return;
        }
        if s.building.get() {
            s.invalidated.set(true);
        }
        if let Some(observers) = s.observers.get() {
            // One-shot dependencies are installed again when the consumer repaints.
            let consumers = observers.consumers.take();
            for c in consumers.into_iter().filter_map(|w| w.upgrade()) {
                update(&c);
            }
            if let Some(f) = observers.root.get() {
                f();
            }
        }
        at = s.parent();
    }
}

pub fn hide(o: &Obj, on: bool) {
    change_count(&state(o).culled, on);
    hide_drawing(o, on);
}

fn change_count(count: &Cell<u32>, add: bool) {
    count.set(if add { count.get() + 1 } else { count.get().saturating_sub(1) });
}

pub(crate) fn hide_drawing(o: &Obj, on: bool) {
    change_count(&state(o).hidden, on);
    if let Some(p) = parent_item(o) {
        restack(&p);
    }
}

/// Hides an item until a view takes it with [`take_unplaced`].
pub(crate) fn hide_unplaced(o: &Obj) {
    if !state(o).unplaced.replace(true) {
        hide(o, true);
    }
}

/// Whether it was hidden by [`hide_unplaced`]. The caller has to show it.
pub(crate) fn take_unplaced(o: &Obj) -> bool {
    let s = state(o);
    if !s.unplaced.take() {
        return false;
    }
    if let Some(obs) = s.observers.get() {
        for child in obs.hidden_with_row.take().into_iter().filter_map(|w| w.upgrade()) {
            hide(&child, false);
        }
    }
    true
}

fn hide_with_row(o: &Obj, parent: &Obj) {
    for owner in std::iter::successors(o.parent(), Obj::parent) {
        if owner == *parent {
            return;
        }
        if let Some(s) = owner.base_state::<ItemState>()
            && s.unplaced.get()
        {
            let children = &s.observers().hidden_with_row;
            if state(o).hidden.get() > 0 && children.borrow().iter().any(|w| w.is(o)) {
                continue;
            }
            children.borrow_mut().push(o.downgrade());
            hide(o, true);
        }
    }
}

/// Makes an item the top of a tree that `f` hears of when it needs drawing again.
pub fn set_root(o: &Obj, f: impl Fn() + 'static) {
    new_revision();
    let _ = state(o).observers().root.set(Rc::new(f));
    crate::animator::attached(o.engine());
}

pub(crate) fn has_root(o: &Obj) -> bool {
    let mut at = Some(o.clone());
    while let Some(item) = at {
        if state(&item).observers.get().is_some_and(|v| v.root.get().is_some()) {
            return true;
        }
        at = parent_item(&item);
    }
    false
}

/// What the item and all below it draw, in the item's own coordinates.
pub fn tree(o: &Obj) -> Rc<DisplayList> {
    let list = contents(o);
    if o.has_group(item::LAYER)
        && let Some(l) = o.obj(item::LAYER)
        && l.flag(layer::ENABLED)
    {
        return crate::texture::layer_tree(o, &l, list);
    }
    list
}

pub(crate) fn contents(o: &Obj) -> Rc<DisplayList> {
    let s = state(o);
    if let Some(t) = &*s.tree.borrow()
        && t.is_whole()
    {
        return t.list.clone();
    }
    if s.building.replace(true) {
        return Rc::default();
    }
    new_revision();
    s.invalidated.set(false);
    // Handed on: those further up get a new branch in every frame.
    let mut relink = None;
    let list = s
        .tree
        .take()
        .filter(|cache| !cache.is_whole())
        .and_then(|mut cache| {
            relink = cache.relink.take();
            for r in relink.iter_mut().flat_map(|r| r.drain(..)) {
                let c = r.child.upgrade()?;
                let new = if r.placed { Some(placed(&c)?) } else { None };
                let t = tree(&c);
                if t.cmds.is_empty() || s.invalidated.get() {
                    return None;
                }
                // Never mutate an earlier frame still held by the renderer.
                let cmd = &mut Rc::make_mut(&mut cache.list).cmds[r.index];
                let Cmd::Child { transform, opacity, list } = cmd else { return None };
                *list = t;
                if let Some(new) = new {
                    (*transform, *opacity) = (new.0.affine()?, new.1);
                }
            }
            Some(cache.list)
        })
        .unwrap_or_else(|| build_tree(o, s));
    s.building.set(false);
    if !s.invalidated.get() {
        s.tree.replace(Some(CachedTree { list: list.clone(), relink }));
    }
    list
}

fn build_tree(o: &Obj, s: &ItemState) -> Rc<DisplayList> {
    #[cfg(feature = "delegate-profile")]
    dux_engine::delegate_profile::count(|c| c.display_lists += 1);
    let mut list = roomy();
    let visual = s.visual.get();
    let clip = o.flag(item::CLIP).then(|| match visual {
        Some(v) => v.clip(o),
        None => Clip { rect: local_rect(o), radii: [0.0; 4] },
    });
    if let Some(c) = &clip {
        list.cmds.push(Cmd::PushClip(c.clone()));
    }
    let children = paint_order(o);
    let above = children.partition_point(|c| c.num(item::Z) < 0.0);
    children[..above].iter().for_each(|c| child(c, &mut list));
    if let Some(v) = visual {
        // Painting may settle bindings that invalidate this very item.
        let cached = s.content.borrow().clone();
        let content = cached.unwrap_or_else(|| {
            let mut own = roomy();
            v.paint(o, &mut own);
            kept(own)
        });
        if !s.invalidated.get() {
            *s.content.borrow_mut() = Some(content.clone());
        }
        if !content.cmds.is_empty() {
            list.cmds.push(Cmd::List(content));
        }
    }
    children[above..].iter().for_each(|c| child(c, &mut list));
    if clip.is_some() {
        list.cmds.push(Cmd::PopClip);
    }
    let list = match visual {
        Some(v) => v.wrap(o, list),
        None => list,
    };
    // Nothing but what the item itself draws.
    if let [Cmd::List(own)] = &list.cmds[..] {
        let own = own.clone();
        give_back(list.cmds);
        return own;
    }
    kept(list)
}

thread_local!(static ROOM: RefCell<Vec<Vec<Cmd>>> = const { RefCell::new(Vec::new()) });

/// An empty list to put together: how much will be in it isn't known yet.
fn roomy() -> DisplayList {
    DisplayList { cmds: ROOM.with_borrow_mut(Vec::pop).unwrap_or_default() }
}

fn give_back(mut cmds: Vec<Cmd>) {
    cmds.clear();
    if cmds.capacity() <= 64 {
        ROOM.with_borrow_mut(|room| {
            if room.len() < 16 {
                room.push(cmds);
            }
        });
    }
}

/// Lists stay for as long as their items, so they take no more room than they need. Many items draw nothing.
fn kept(mut list: DisplayList) -> Rc<DisplayList> {
    thread_local!(static EMPTY: Rc<DisplayList> = Rc::default());
    if list.cmds.is_empty() {
        give_back(list.cmds);
        return EMPTY.with(Rc::clone);
    }
    let mut cmds = Vec::with_capacity(list.cmds.len());
    cmds.append(&mut list.cmds);
    give_back(list.cmds);
    Rc::new(DisplayList { cmds })
}

/// The item at the top of a scene, which can be moved and see-through like any other.
pub(crate) fn root(o: &Obj, list: &mut DisplayList) {
    match placed(o) {
        Some((at, 1.)) if at == Affine::IDENTITY.into() => list.cmds.push(Cmd::List(tree(o))),
        _ => child(o, list),
    }
}

fn child(c: &Obj, list: &mut DisplayList) {
    let Some((transform, opacity)) = placed(c) else { return };
    let t = tree(c);
    if !t.cmds.is_empty() {
        let (transform, opacity, t) = if let Some(flat) = transform.affine() {
            (flat, opacity, t)
        } else {
            let rect = paint_area(c);
            if rect.is_empty() {
                return;
            }
            // Item opacity applies to each drawing operation, including
            // overlapping children, before sampling the plane.
            let t = if opacity == 1. {
                t
            } else {
                Rc::new(DisplayList { cmds: vec![Cmd::Child { transform: Affine::IDENTITY, opacity, list: t }] })
            };
            let mut plane = state(c).observers().tilt.borrow_mut();
            let capture = plane.get_or_insert_with(Box::default);
            (Affine::IDENTITY, 1., transform.draw(capture.plane(rect, t)))
        };
        list.cmds.push(Cmd::Child { transform, opacity, list: t });
    }
}

/// Include children extending beyond an unclipped rotation plane.
fn paint_area(o: &Obj) -> Rect {
    let mut r = local_rect(o);
    if !o.flag(item::CLIP) {
        for child in children(o) {
            if let Some((m, _)) = placed(&child) {
                r = r.union(m.map_rect(paint_area(&child)));
            }
        }
    }
    r
}

/// Where and how opaque a child is drawn. `None` when it isn't.
fn placed(c: &Obj) -> Option<(Projection, f32)> {
    let opacity = crate::animator::value(c, item::OPACITY);
    // A hidden item's texture still includes children that inherit its invisibility.
    if state(c).hidden.get() > 0 || !wants_visible(c) || opacity <= 0.0 {
        return None;
    }
    Some((transform_to_parent(c, |s| crate::animator::value(c, s)), opacity as f32))
}

// Coordinates

/// It is scaled, rotated or transformed in another way now.
pub(crate) fn turned(o: &Obj) {
    if let Some(obs) = state(o).observers.get()
        && obs.tilt.borrow().is_some()
        && to_parent(o).affine().is_some()
    {
        obs.tilt.take();
    }
    reach::moved(o);
    placement(o);
    crate::flipable::turned(o);
    tell(o, Change::Transform);
}

/// Where `scale` and `rotation` turn around, in the item's own coordinates.
pub fn origin(o: &Obj) -> Point {
    let at = o.num(item::TRANSFORM_ORIGIN) as i32;
    let part = |i: i32| f64::from(i) / 2.0;
    Point::new(o.num(item::WIDTH) * part(at % 3), o.num(item::HEIGHT) * part(at / 3))
}

/// From an item's coordinates to its parent's.
pub fn to_parent(o: &Obj) -> Projection {
    transform_to_parent(o, |s| o.num(s))
}
fn transform_to_parent(o: &Obj, value: impl Fn(Slot) -> f64) -> Projection {
    let mut m = Projection::from(Affine::translate(value(item::X), value(item::Y)));
    // As with children, a completed item with no list has no pending transform.
    if (!o.is_complete() || o.has_list(item::TRANSFORM))
        && let Value::List(l) = o.get(item::TRANSFORM)
    {
        for t in l.to_vec().iter().rev() {
            m = m.then_inner(transform::matrix(t));
        }
    }
    let (scale, turn) = (value(item::SCALE), value(item::ROTATION));
    if scale != 1.0 || turn != 0.0 {
        let c = origin(o);
        m = m
            .then_inner(Affine::translate(c.x, c.y))
            .then_inner(Affine::rotate(turn))
            .then_inner(Affine::scale(scale, scale))
            .then_inner(Affine::translate(-c.x, -c.y));
    }
    m
}

/// From an item's coordinates to those of the top of its tree.
pub fn to_scene(o: &Obj) -> Projection {
    let mut m = to_parent(o);
    let mut at = parent_item(o);
    while let Some(p) = at {
        m = to_parent(&p).then_inner(m);
        at = parent_item(&p);
    }
    m
}

/// Where the origin of an item is in its scene, if it and all around it are only moved.
fn offset_in_scene(o: &Obj) -> Option<Point> {
    let mut all = Point::default();
    let mut at = Some(o.clone());
    while let Some(o) = at {
        if !o.is_complete() || o.has_list(item::TRANSFORM) || o.num(item::SCALE) != 1.0 || o.num(item::ROTATION) != 0.0
        {
            return None;
        }
        let known = state(&o).bounds.get();
        all.x += if known.x.is_nan() { o.num(item::X) } else { known.x };
        all.y += if known.y.is_nan() { o.num(item::Y) } else { known.y };
        at = parent_item(&o);
    }
    Some(all)
}

/// From one item's coordinates to another's, or the scene's without one.
pub fn map(from: &Obj, to: Option<&Obj>) -> Option<Projection> {
    // Mostly nothing is turned or scaled.
    if let Some(up) = offset_in_scene(from)
        && let Some(down) = to.map_or(Some(Point::default()), offset_in_scene)
    {
        return Some(Affine::translate(up.x - down.x, up.y - down.y).into());
    }
    let up = to_scene(from);
    Some(match to {
        Some(t) => to_scene(t).inverse()?.then_inner(up),
        None => up,
    })
}

/// Whether a point in the item's coordinates is in it, with its mask.
pub fn contains(o: &Obj, p: Point) -> bool {
    let Some(mask) = o.obj(item::CONTAINMENT_MASK) else {
        return state(o).visual.get().map_or_else(|| local_rect(o).contains(p), |v| v.contains(o, p));
    };
    if is_item(&mask) {
        return map(o, Some(&mask)).is_some_and(|m| contains(&mask, m.map(p)));
    }
    match o.engine().invoke(&mask, "contains", &[Value::Point(p)]) {
        Some(Ok(v)) => v.truthy(),
        _ => local_rect(o).contains(p),
    }
}

/// As [`contains`] for what clips, which also has the points on its right and lower edge.
pub(crate) fn touches(o: &Obj, p: Point) -> bool {
    if o.obj(item::CONTAINMENT_MASK).is_some() {
        return contains(o, p);
    }
    state(o).visual.get().map_or_else(|| local_rect(o).reaches(p), |v| v.touches(o, p))
}

pub(crate) fn is_odd(o: &Obj) -> bool {
    state(o).visual.get().is_some_and(|v| v.is_odd())
}

/// `(point)`, `(x, y)`, `(rect)` or `(x, y, width, height)`.
fn point_arg(a: &[Value]) -> Option<(Point, Option<(f64, f64)>)> {
    match a.first()? {
        Value::Point(p) => Some((*p, None)),
        Value::Vec2(v) => Some((Point::new(f64::from(v[0]), f64::from(v[1])), None)),
        Value::Rect(r) => Some((Point::new(r.x, r.y), Some((r.w, r.h)))),
        x => {
            let n = |i: usize| a.get(i).map(Value::number);
            Some((Point::new(x.number(), n(1)?), n(2).zip(n(3))))
        }
    }
}

fn mapped(m: Projection, (p, size): (Point, Option<(f64, f64)>)) -> Value {
    match size {
        Some((w, h)) => Value::rect(m.map_rect(Rect::new(p.x, p.y, w, h))),
        // What is no number in one direction says nothing of the other.
        None if p.x.is_nan() != p.y.is_nan() => {
            let known = m.map(Point::new(if p.x.is_nan() { 0.0 } else { p.x }, if p.y.is_nan() { 0.0 } else { p.y }));
            Value::Point(if p.x.is_nan() { Point { x: p.x, ..known } } else { Point { y: p.y, ..known } })
        }
        None => Value::Point(m.map(p)),
    }
}

fn map_method(o: &Obj, a: &[Value], to: bool) -> R {
    let name = if to { "mapToItem" } else { "mapFromItem" };
    let other = match a.first() {
        Some(Value::Null | Value::Undefined) => None,
        Some(Value::Object(i)) if is_item(i) => Some(i.clone()),
        other => {
            let got = other.map(Value::to_string).unwrap_or_default();
            return Err(Error::new(format!("{name}() given argument \"{got}\" which is neither null nor an Item")));
        }
    };
    let Some(at) = a.get(1..).and_then(point_arg) else { return Err(Error::new("Insufficient arguments")) };
    let m = if to { map(o, other.as_ref()) } else { back(o, other.as_ref()) };
    Ok(mapped(m.unwrap_or_default(), at))
}

fn back(o: &Obj, from: Option<&Obj>) -> Option<Projection> {
    match from {
        Some(f) => map(f, Some(o)),
        None => to_scene(o).inverse(),
    }
}

fn map_global(o: &Obj, a: &[Value], to: bool) -> R {
    let Some(at) = point_arg(a) else { return Err(Error::new("Insufficient arguments")) };
    let at_screen = scene::of(o).map_or_else(Point::default, |s| s.origin());
    let to_screen = Affine::translate(at_screen.x, at_screen.y);
    let m = if to {
        map(o, None).map(|m| Projection::from(to_screen).then_inner(m))
    } else {
        back(o, None).and_then(|m| Some(m.then_inner(to_screen.inverse()?)))
    };
    Ok(mapped(m.unwrap_or_default(), at))
}

fn child_at(o: &Obj, a: &[Value]) -> R {
    let Some((p, _)) = point_arg(a) else { return Err(Error::new("Insufficient arguments")) };
    // In the order they were declared: z doesn't count here.
    let Value::List(children) = o.get(item::CHILDREN) else { return Ok(Value::Null) };
    let hit =
        children.to_vec().into_iter().rev().find(|c| {
            c.flag(item::VISIBLE) && to_parent(c).inverse().is_some_and(|m| local_rect(c).contains(m.map(p)))
        });
    Ok(Value::object(hit))
}

// Parents

/// Gives an item another visual parent, or whatever has one for it another owner.
pub fn set_parent_item(o: &Obj, parent: Option<&Obj>) {
    o.set_object(state(o).belongs.get().map_or(item::PARENT, Slot::from), parent);
}

/// Items of this kind are shown elsewhere than where they belong. `slot` holds their owner, which is what QML and
/// [`set_parent_item`] mean by the parent, and [`show_in`] says where they are shown.
pub fn set_apart(o: &Obj, slot: Slot) {
    state(o).belongs.set(Some(slot as u16));
}

/// Whether an item takes part in the layout of the item it belongs to.
pub fn is_laid_out(o: &Obj) -> bool {
    is_item(o) && state(o).belongs.get().is_none()
}

/// Gives an item another visual parent, also one that is set apart.
pub fn show_in(o: &Obj, parent: Option<&Obj>) {
    o.set(item::PARENT, Value::object(parent.cloned()));
}

/// Stores what an item holds without showing it.
pub(crate) fn keep(o: &Obj, given: &Obj) {
    if given.parent().is_none() {
        given.set_parent(Some(o));
    }
    if let Value::List(l) = o.get(item::RESOURCES) {
        l.push(given.clone());
    }
    crate::handlers::belong(given, o);
}

/// The item it belongs to: its visual parent, unless it is set apart.
pub fn owner_item(o: &Obj) -> Option<Obj> {
    o.obj(state(o).belongs.get().map_or(item::PARENT, Slot::from))
}

/// Puts these of its children last, in this order.
pub fn put_last(p: &Obj, last: &[Obj]) {
    let mine = children(p);
    // One item can be two parts of a control.
    let once = last.iter().enumerate().filter(|(i, c)| mine.contains(c) && !last[..*i].contains(c));
    let last: Vec<Obj> = once.map(|(_, c)| c.clone()).collect();
    if !mine.ends_with(&last) {
        edit_children(p, |all| {
            all.edit(|all| {
                all.retain(|c| !last.contains(c));
                all.extend(last);
            })
        });
    }
}

/// The state of an item if nobody would hear of it when its children are others.
fn has_quiet_children(p: &Obj) -> Option<&ItemState> {
    let s = p.base_state::<ItemState>()?;
    let is_quiet = s.observers.get().is_none()
        && s.watchers.borrow().is_empty()
        && p.is_complete()
        && !p.is_ending()
        && p.has_only_base()
        && !p.may_hear_any(&[item::CHILDREN, item::VISIBLE_CHILDREN, item::CHILDREN_RECT]);
    is_quiet.then_some(s)
}

fn edit_children(p: &Obj, f: impl FnOnce(&ObjList)) {
    if let Value::List(l) = p.get(item::CHILDREN) {
        f(&l);
        let s = state(p);
        s.tell(p, Change::Children);
        reach::reordered(p, s);
        s.invalidate(p, false, None);
        p.list_changed(item::CHILDREN);
    }
}

/// A script put it at the end of `children`, here or in what has them elsewhere. One that is a child already goes last.
pub fn add_child(o: &Obj, given: &Obj) {
    if !is_laid_out(given) {
        o.engine().warn(&Error::new(format!("Cannot append {given} to a QML list of QQuickItem*")));
    } else if parent_item(given).as_ref() == Some(o) {
        put_last(o, std::slice::from_ref(given));
    } else {
        set_parent_item(given, Some(o));
    }
}

/// Whether it was one.
pub fn take_child(o: &Obj, given: &Obj) -> bool {
    let is_child = is_laid_out(given) && parent_item(given).as_ref() == Some(o);
    if is_child {
        set_parent_item(given, None);
    }
    is_child
}

/// The same for `data`, where one that is a child already stays where it is.
pub fn add_data(o: &Obj, given: &Obj) {
    if is_laid_out(given) {
        if parent_item(given).as_ref() != Some(o) {
            set_parent_item(given, Some(o));
        }
    } else if !is_resource(o, given) {
        // A class may do more with it, as `Shape` with its paths.
        dux_engine::create::append(o, item::DATA, given);
        o.list_changed(item::RESOURCES);
    }
}

pub fn take_data(o: &Obj, given: &Obj) {
    if !take_child(o, given) {
        take_resource(o, given);
    }
}

fn is_resource(o: &Obj, given: &Obj) -> bool {
    matches!(o.get(item::RESOURCES), Value::List(l) if l.view(|all| all.contains(given)))
}

fn add_resource(o: &Obj, given: &Obj) {
    if !is_resource(o, given) {
        keep(o, given);
        o.list_changed(item::RESOURCES);
    }
}

fn take_resource(o: &Obj, given: &Obj) {
    if let Value::List(l) = o.get(item::RESOURCES)
        && l.remove(given)
    {
        o.list_changed(item::RESOURCES);
    }
}

/// Puts a child right before or after a sibling in the order they are drawn and walked in.
pub fn place(o: &Obj, sibling: &Obj, after: bool) {
    let Some(p) = parent_item(o) else { return };
    if parent_item(sibling).as_ref() != Some(&p) || o == sibling {
        return;
    }
    let Value::List(l) = p.get(item::CHILDREN) else { return };
    l.place(o, sibling, after);
    reach::reordered(&p, state(&p));
    restack(&p);
    tell(o, Change::Order);
}

/// Whether what `o` is in shows its children. Only the root of a scene is visible without a parent.
fn lets_show(o: &Obj, s: &ItemState) -> bool {
    match s.parent() {
        Some(p) => p.stored_flag(item::VISIBLE),
        None => scene::of(o).is_some_and(|s| s.content() == o),
    }
}

// Parenting happens before later siblings have ids. Inherit the parent's current
// flags now. Its bindings propagate any changes when the component is ready.
/// Whether it changed: the caller tells the parent's `visibleChildren` of that, once for all of them.
pub(crate) fn settle_visible(o: &Obj) -> bool {
    settle_visible_of(o, state(o))
}

fn settle_visible_of(o: &Obj, s: &ItemState) -> bool {
    let on = s.visible.get() && lets_show(o, s);
    if on == o.stored_flag(item::VISIBLE) {
        return false;
    }
    // Most are new, or have nothing in them.
    if !o.has_list(item::CHILDREN) && o.set_own(item::VISIBLE, on) {
        s.shown_or_hidden(o);
        s.tell(o, Change::Visible);
        return true;
    }
    s.implicit.set(true);
    let changed = show(o, s, on);
    s.implicit.set(false);
    changed
}

/// Writes `visible`. As in Qt, `visibleChildren` is told of once, after all the children and the item itself.
fn show(o: &Obj, s: &ItemState, on: bool) -> bool {
    // A handler can write it again meanwhile.
    let outer = s.shown.replace(Shown::Asked);
    o.set(item::VISIBLE, on);
    let shown = s.shown.replace(outer);
    if shown == Shown::WithChildren {
        o.announce(item::VISIBLE_CHILDREN);
    }
    shown != Shown::Asked
}

/// Tells that an item shows other children than before.
#[inline]
fn tell_visible_children(p: &Obj) {
    if !p.may_be_heard(item::VISIBLE_CHILDREN) {
        return;
    }
    let many = &state(p).many;
    if many.get() == Many::No {
        p.announce(item::VISIBLE_CHILDREN);
    } else {
        many.set(Many::Changed);
    }
}

/// Runs `f`, which changes the children of `p` more than once. Its `visibleChildren` is told of after that, where Qt
/// tells of each: every row may look through all the others then, and finds them in their places.
pub(crate) fn together(p: Option<&Obj>, f: impl FnOnce()) {
    let Some(p) = p.filter(|p| state(p).many.get() == Many::No) else { return f() };
    let many = &state(p).many;
    many.set(Many::Yes);
    f();
    if many.replace(Many::No) == Many::Changed {
        p.announce(item::VISIBLE_CHILDREN);
    }
}

/// Takes an item that is about to end out of its parent, while its handlers still run.
pub(crate) fn take_out(o: &Obj) {
    let leaving = &state(o).leaving;
    leaving.set(true);
    show_in(o, None);
    leaving.set(false);
}

/// [`settle_visible`] in an item that leaves. What it owns is never seen again, but can still be asked.
/// One that nobody listens to doesn't count as changed.
fn leave_sight(o: &Obj) -> bool {
    if !o.stored_flag(item::VISIBLE) {
        return false;
    }
    let is_guest = || parent_item(o).is_some_and(|p| !std::iter::successors(o.parent(), Obj::parent).any(|a| a == p));
    if is_guest() {
        return settle_visible(o);
    }
    if o.may_be_heard(item::VISIBLE) {
        let leaving = &state(o).leaving;
        leaving.set(true);
        let changed = settle_visible(o);
        leaving.set(false);
        return changed;
    }
    o.set_quiet(item::VISIBLE, false);
    lists_changed();
    if present_children(o).iter().map(leave_sight).fold(false, |any, changed| any | changed) {
        o.announce(item::VISIBLE_CHILDREN);
    }
    false
}

/// Whether something listens for what changes when the item that `o` belongs to leaves the scene, or can look then.
pub(crate) fn notices_leaving(o: &Obj) -> bool {
    const SLOTS: [Slot; 3] = [item::VISIBLE, item::ACTIVE_FOCUS, item::ENABLED];
    let (hears, named) = (SLOTS.iter().any(|&s| o.may_be_heard(s)), o.may_hear_named());
    if !hears && !named {
        // Its properties are those of the window.
        return o.is_class(&crate::window::ATTACHED)
            && (0..crate::window::attached::WINDOW + 1).any(|s| o.may_be_heard(s));
    }
    if named && o.is_class(&builtin::COMPONENT_ATTACHED) {
        return o.is_heard(builtin::component_attached::DESTRUCTION);
    }
    is_item(o)
        && (named && o.is_listened(item::WINDOW_CHANGED)
            || SLOTS.iter().any(|&s| o.may_be_heard(s) && o.stored_flag(s) == (s != item::ENABLED)))
}

/// Whether `child` goes along with `o` and so isn't told that it is gone. Its own handlers may still run after that.
pub(crate) fn ends_with(child: &Obj, o: &Obj) -> bool {
    o.is_ending()
        && (child.is_ending() || o.is_dying() && std::iter::successors(child.parent(), Obj::parent).any(|p| p == *o))
}

fn settle_enabled(o: &Obj, s: &ItemState) {
    let on = s.enabled.get() && s.parent().is_none_or(|p| p.stored_flag(item::ENABLED));
    if on == o.stored_flag(item::ENABLED) {
        return;
    }
    s.implicit.set(true);
    o.set(item::ENABLED, on);
    s.implicit.set(false);
}

/// Whether `visible` is being written because of a parent.
pub fn is_settling(o: &Obj) -> bool {
    state(o).implicit.get()
}

/// Gives an item a size other than its implicit one until that changes again.
pub fn fit(o: &Obj, w: f64, h: f64) {
    let s = state(o);
    let before = s.implicit.replace(true);
    o.set_together(&[(item::WIDTH, w.into()), (item::HEIGHT, h.into())]);
    s.implicit.set(before);
}

/// Whether the item itself was told to be visible, whatever its parents are.
pub fn wants_visible(o: &Obj) -> bool {
    state(o).visible.get()
}

/// Only items whose childrenRect was read have this. A view moves and
/// resizes many delegates per frame. Cache their rectangles without
/// retaining the delegates or rereading every sibling's four properties.
#[derive(Default)]
struct ChildrenBox {
    children: Vec<(u64, Rect)>,
    rect: Rect,
}

impl ChildrenBox {
    fn collect(o: &Obj) -> Self {
        let mut bounds =
            Self { children: children(o).iter().map(|c| (c.id(), geometry(c))).collect(), ..Self::default() };
        bounds.measure();
        bounds
    }

    fn measure(&mut self) {
        let union = |a: Rect, b: Rect| {
            let (x, y) = (a.x.min(b.x), a.y.min(b.y));
            Rect::new(x, y, a.right().max(b.right()) - x, a.bottom().max(b.bottom()) - y)
        };
        // Removing the last child preserves the old origin in Qt.
        self.rect = self
            .children
            .iter()
            .map(|(_, r)| *r)
            .reduce(union)
            .unwrap_or_else(|| Rect::new(self.rect.x, self.rect.y, 0., 0.));
    }

    fn update(&mut self, id: u64, rect: Option<Rect>) {
        match (self.children.iter().position(|(i, _)| *i == id), rect) {
            (Some(i), Some(r)) if self.children[i].1 == r => return,
            (Some(i), Some(r)) => self.children[i].1 = r,
            (Some(i), None) => {
                self.children.swap_remove(i);
            }
            (None, Some(r)) => self.children.push((id, r)),
            (None, None) => return,
        }
        self.measure();
    }
}

fn update_children_box(o: &Obj, child: Option<&Obj>) {
    let Some(observers) = state(o).observers.get() else { return };
    let known = &observers.children_box;
    if known.borrow().is_none() {
        return;
    }
    // Reading geometry can run QML. Never hold the cache borrowed across it.
    let changed = if let Some(c) = child {
        let rect = (parent_item(c).as_ref() == Some(o)).then(|| geometry(c));
        let mut cache = known.borrow_mut();
        let Some(bounds) = cache.as_mut() else { return };
        let before = bounds.rect;
        bounds.update(c.id(), rect);
        bounds.rect != before
    } else {
        let bounds = ChildrenBox::collect(o);
        let rect = bounds.rect;
        known.replace(Some(bounds)).is_some_and(|old| old.rect != rect)
    };
    if changed {
        o.announce(item::CHILDREN_RECT);
    }
}

impl ItemState {
    fn read_size(&self, o: &Obj, r: &mut Rect) {
        if r.w.is_nan() {
            r.w = o.num(item::WIDTH);
        }
        if r.h.is_nan() {
            r.h = o.num(item::HEIGHT);
        }
    }

    // set_together stores all coordinates before the first changed callback.
    // Invalidate while filtering so that callback already sees every write.
    // NaN cannot be assigned to these properties.
    fn forget_coordinate(&self, slot: Slot) {
        let mut r = self.bounds.get();
        match slot {
            item::X => r.x = f64::NAN,
            item::Y => r.y = f64::NAN,
            item::WIDTH => r.w = f64::NAN,
            _ => r.h = f64::NAN,
        }
        self.bounds.set(r);
    }

    // Only application callbacks see the full previous rectangle. Native
    // positioners and anchors compare sizes, and a QML target still under
    // construction defers even that comparison until completion.
    fn before_geometry(&self, o: &Obj) -> Rect {
        let mut size = false;
        {
            let watches = self.watchers.borrow();
            for (_, watch) in watches.iter() {
                match watch {
                    Watch::Callback(_) => {
                        drop(watches);
                        return geometry(o);
                    }
                    Watch::Placed(_) => size = true,
                    Watch::Anchors(..) if !size => size = o.is_complete() || o.ctx().is_none(),
                    _ => (),
                }
            }
        }
        if size { local_rect(o) } else { Rect::default() }
    }

    fn follow_implicit(&self, o: &Obj, wide: bool) {
        let (slot, to) = if wide {
            (item::WIDTH, o.num(item::IMPLICIT_WIDTH))
        } else {
            (item::HEIGHT, o.num(item::IMPLICIT_HEIGHT))
        };
        self.implicit.set(true);
        o.set(slot, to);
        self.implicit.set(false);
    }

    /// Moves an item to another parent if it has no children and nothing but its parents would notice. Else this is for
    /// the filter and [`Native::changed`](dux_engine::Native::changed), which this has to come to the same as.
    fn move_quietly(&self, o: &Obj, to: Option<&Obj>) -> bool {
        let from = self.parent();
        if from.as_ref() == to {
            return to.is_some() && self.joined.get();
        }
        let (old, new) = (from.as_ref().map(has_quiet_children), to.map(has_quiet_children));
        let is_plain = !matches!(old, Some(None))
            && !matches!(new, Some(None))
            && o.is_complete()
            && !o.is_ending()
            && self.watchers.borrow().is_empty()
            && !o.may_hear_named()
            && !o.may_hear_any(&[item::PARENT, item::VISIBLE, item::ENABLED])
            && self.inherited.get() == 0
            && self.unpolished.get() == 0
            && self.belongs.get().is_none()
            && !self.leaving.get()
            && !self.showing.get()
            && self.joined.get() == from.is_some()
            && to != Some(o)
            && !o.has_list(item::CHILDREN)
            && !crate::attached::hears(o);
        if !is_plain {
            return false;
        }
        let list = |p: Option<&Obj>| p.map(|p| p.ready_list(item::CHILDREN));
        let (old_list, new_list) = (list(from.as_ref()), list(to));
        if matches!(old_list, Some(None)) || matches!(new_list, Some(None)) {
            return false;
        }
        let old = old.flatten().zip(old_list.flatten());
        let new = new.flatten().zip(new_list.flatten());
        o.swap_quiet(item::PARENT, Value::object(to.cloned()));
        self.visual_parent.replace(to.map(Obj::downgrade).unwrap_or_default());
        if o.is_script_owned() {
            self.stay(o);
        }
        self.notified.set(0);
        if let (Some(p), Some((s, all))) = (&from, old) {
            all.remove(o);
            reach::reordered(p, s);
            s.invalidate(p, false, None);
        }
        let is_same_scene = match &new {
            Some((s, _)) => self.scene.borrow().same(&s.scene.borrow()),
            None => self.scene.borrow().same(&Default::default()),
        };
        if !is_same_scene {
            scene::reparented(o, from.as_ref());
        }
        if let (Some(p), Some((s, all))) = (to, &new) {
            if from.is_some() {
                hide_with_row(o, p);
            }
            all.push(o.clone());
            reach::reordered(p, s);
            s.invalidate(p, false, None);
        }
        self.joined.set(to.is_some());
        let shown = |p: Option<&Obj>| p.map_or_else(|| lets_show(o, self), |p| p.stored_flag(item::VISIBLE));
        let on = self.visible.get() && shown(to);
        if on != o.stored_flag(item::VISIBLE) {
            o.swap_quiet(item::VISIBLE, on.into());
            lists_changed();
            if let (Some(p), Some((s, _))) = (to, &new) {
                reach::moved_in(p, s, o);
                s.invalidate(p, false, None);
            }
        }
        settle_enabled(o, self);
        crate::attached::reparented(o, from);
        crate::animator::attached(o.engine());
        true
    }

    fn moved(&self, o: &Obj, old: Rect, slot: Slot) {
        let axis =
            if matches!(slot, item::X | item::WIDTH) { anchor_lines::HORIZONTAL } else { anchor_lines::VERTICAL };
        if let Some(a) = self.anchors.get() {
            a.moved(o, slot, axis);
        }
        self.tell_axis(o, Change::Geometry(old), axis);
        if let Some(p) = self.parent() {
            update_children_box(&p, Some(o));
        }
    }
}

impl dux_engine::Native for ItemState {
    fn ignores_declared(&self) -> bool {
        true
    }

    fn renew(&mut self) -> bool {
        let mut anchors = self.anchors.take().or_else(|| self.spare.anchors.take());
        if let Some(a) = &mut anchors {
            a.renew();
        }
        let mut station = self.station.take().or_else(|| self.spare.station.take());
        if let Some(s) = &mut station {
            **s = Station::default();
        }
        let mut watchers = self.watchers.take();
        watchers.clear();
        let mut reach = self.reach.take();
        if let Some(k) = &mut reach {
            k.clear();
        }
        *self = Self {
            reach: RefCell::new(reach),
            watchers: RefCell::new(watchers),
            spare: Spare { anchors: Cell::new(anchors), station: Cell::new(station) },
            ..Self::default()
        };
        true
    }

    fn init_field(&self, o: &Obj, slot: Slot, field: dux_engine::Atom, value: &Value) -> bool {
        slot == item::ANCHOR_GROUP && anchor_lines::init_field(o, field, value)
    }

    dux_engine::filter_slots! {
        |self, o, slot, value| {
            item::PALETTE => {
                crate::palette::assign(o, slot, &value);
                return None;
            }
            item::X | item::Y | item::WIDTH | item::HEIGHT => {
                value.as_number().filter(|n| !n.is_nan())?;
                self.forget_coordinate(slot);
                if matches!(slot, item::WIDTH | item::HEIGHT) && !self.implicit.get() {
                    let (w, h) = self.sized.get();
                    self.sized.set((w || slot == item::WIDTH, h || slot == item::HEIGHT));
                }
            }
            item::OPACITY => {
                let opacity = value.as_number().filter(|n| !n.is_nan())?;
                return Some(Value::Number(opacity.clamp(0.0, 1.0)));
            }
            item::VISIBLE | item::ENABLED if !self.implicit.get() && !(slot == item::VISIBLE && self.showing.take()) => {
                let on = matches!(value, Value::Bool(true));
                if slot == item::VISIBLE {
                    if self.visible.replace(on) == on {
                        return Some(Value::Bool(o.stored_flag(slot)));
                    }
                    let parent = self.parent();
                    let on = match &parent {
                        Some(p) if !p.stored_flag(slot) => {
                            restack(p);
                            false
                        }
                        Some(_) => on,
                        None => on && lets_show(o, self),
                    };
                    // Most have nobody to tell, and needn't be written a second time.
                    let heard = |o: &Obj| o.may_be_heard(item::VISIBLE_CHILDREN);
                    if !(heard(o) || parent.as_ref().is_some_and(heard)) || on == o.stored_flag(slot) {
                        return Some(Value::Bool(on));
                    }
                    self.showing.set(true);
                    if show(o, self, on)
                        && let Some(p) = &parent
                        // Who heard of it may have moved it already, which told them if it was visible.
                        && (!o.stored_flag(slot) || self.parent().as_ref() == Some(p))
                    {
                        tell_visible_children(p);
                    }
                    return None;
                }
                self.enabled.set(on);
                return Some(Value::Bool(on && self.parent().is_none_or(|p| p.stored_flag(slot))));
            }
            item::STATE if crate::states::refuses(o, &value) => { return None; }
            item::FOCUS => {
                focus::set(o, value.truthy(), focus::OTHER);
                return None;
            }
            item::ACTIVE_FOCUS_ON_TAB if !value.truthy() && o.stored_flag(slot) && o.flag(item::ACTIVE_FOCUS) => {
                o.engine().warn(&Error::new(
                    "QQuickItem: Cannot set activeFocusOnTab to false once item is the active focus item.",
                ));
                return None;
            }
            item::PARENT => {
                // An item can't go under itself.
                let mut at = value.as_object();
                // A new leaf cannot be an ancestor of the proposed parent.
                if at.as_ref() != Some(o) && !o.has_list(item::CHILDREN) {
                    return Some(value);
                }
                while let Some(p) = at {
                    if p == *o {
                        o.warn("Can not move item under itself or one of its children");
                        return None;
                    }
                    at = parent_item(&p);
                }
            }
        }
    }

    fn take_object(&self, o: &Obj, slot: Slot, value: Option<&Obj>) -> bool {
        slot == item::PARENT && value.is_none_or(|p| !p.is_destroyed() && is_item(p)) && self.move_quietly(o, value)
    }

    /// Where an item is that no other follows, in a parent that is going to be drawn again already.
    fn take_number(&self, o: &Obj, slot: Slot, n: f64) -> bool {
        if !matches!(slot, item::X | item::Y)
            || n.is_nan()
            || self.anchors.get().is_some()
            || !self.watchers.borrow().is_empty()
        {
            return false;
        }
        let Some(p) = self.parent() else { return false };
        let Some(s) = p.base_state::<Self>() else { return false };
        let has_box = s.observers.get().is_some_and(|v| v.children_box.borrow().is_some());
        if has_box || s.notified.get() != REVISION.get() || s.tree.borrow().is_some() {
            return false;
        }
        let Some(old) = o.replace_number(slot, n) else { return false };
        self.forget_coordinate(slot);
        if old.is_some() {
            self.implicit.set(false);
            reach::moved_in(&p, s, o);
        }
        true
    }

    fn changed(&self, o: &Obj, slot: Slot, old: &Value) {
        match slot {
            item::X | item::Y | item::WIDTH | item::HEIGHT => {
                // What anyone sets from here on is meant.
                self.implicit.set(false);
                // A snapshot would force other geometry bindings to run
                // during construction, before their handlers are connected.
                let mut before = self.before_geometry(o);
                let n = old.number();
                match slot {
                    item::X => before.x = n,
                    item::Y => before.y = n,
                    item::WIDTH => before.w = n,
                    _ => before.h = n,
                }
                if matches!(slot, item::WIDTH | item::HEIGHT) {
                    // A descendant's animation may already have scheduled
                    // this list for replacement. A resize also changes the
                    // transform origin in the parent's Cmd::Child.
                    if self.notified.get() == REVISION.get()
                        && let Some(p) = self.parent()
                    {
                        restack(&p);
                    }
                    self.content.take();
                    reach::forget(o);
                    self.invalidate(o, false, None);
                    crate::texture::resize(o);
                } else if let Some(p) = self.parent()
                    && let Some(s) = p.base_state::<ItemState>()
                {
                    reach::moved_in(&p, s, o);
                    s.invalidate(&p, true, Some((o, self)));
                } else {
                    reach::moved(o);
                }
                self.moved(o, before, slot);
            }
            item::IMPLICIT_WIDTH | item::IMPLICIT_HEIGHT => {
                let wide = slot == item::IMPLICIT_WIDTH;
                let (w, h) = self.sized.get();
                if !(if wide { w } else { h }) {
                    self.follow_implicit(o, wide);
                }
                self.tell(o, if wide { Change::ImplicitWidth } else { Change::ImplicitHeight });
            }
            item::VISIBLE => {
                // Inheritance applies to this write only. A child's handler or
                // binding can already make an explicit write back to us.
                let inherited = self.implicit.take();
                // So is the question of `show`, which another write by a child's handler mustn't answer.
                let asked = self.shown.get() == Shown::Asked;
                if asked {
                    self.shown.set(Shown::Unasked);
                }
                self.shown_or_hidden(o);
                if !inherited {
                    scene::usable_changed(o);
                }
                let settle = if self.leaving.get() { leave_sight } else { settle_visible };
                let children = present_children(o);
                let any =
                    children.iter().filter(|c| !ends_with(c, o)).map(settle).fold(false, |any, changed| any | changed);
                if asked {
                    self.shown.set(if any { Shown::WithChildren } else { Shown::Changed });
                }
                self.tell(o, Change::Visible);
                // Nobody listened before. Who began to meanwhile can have read what isn't so any more.
                if !asked {
                    if any {
                        o.announce(item::VISIBLE_CHILDREN);
                    }
                    if let Some(p) = self.parent() {
                        tell_visible_children(&p);
                    }
                }
            }
            item::ENABLED => {
                let outermost = !self.implicit.take();
                if outermost {
                    scene::usable_changed(o);
                }
                present_children(o).iter().filter(|c| !ends_with(c, o)).for_each(|c| settle_enabled(c, state(c)));
                // A focused child can inherit the change through an unfocused
                // parent. Settle its focus before its enabledChanged handlers.
                focus::refresh(o);
                crate::palette::enabled_changed(o);
            }
            item::ACTIVE_FOCUS_ON_TAB => {
                let policy = o.num(item::FOCUS_POLICY) as u32 & !focus::BY_TAB;
                o.set(item::FOCUS_POLICY, policy | if o.flag(slot) { focus::BY_TAB } else { 0 });
            }
            item::FOCUS_POLICY => {
                reach::forget(o);
                o.set(item::ACTIVE_FOCUS_ON_TAB, o.num(slot) as u32 & focus::BY_TAB != 0);
            }
            item::OPACITY => {
                self.placement(o);
                self.tell(o, Change::Opacity);
            }
            item::Z => {
                if let Some(p) = self.parent() {
                    reach::reordered(&p, state(&p));
                    restack(&p);
                }
            }
            item::ROTATION | item::SCALE | item::TRANSFORM_ORIGIN => turned(o),
            item::CLIP => {
                reach::forget(o);
                self.invalidate(o, false, None);
            }
            item::CONTAINMENT_MASK => reach::forget(o),
            item::SMOOTH | item::ANTIALIASING => update(o),
            item::BASELINE_OFFSET => {
                self.baseline.set(o.num(slot));
                if self.anchors.get().is_some() {
                    anchor_lines::own_geometry_changed(o);
                }
                self.tell(o, Change::Baseline);
            }
            item::PARENT => {
                let previous =
                    self.visual_parent.replace(o.stored_obj(slot).map(|p| p.downgrade()).unwrap_or_default());
                if o.is_script_owned() {
                    self.stay(o);
                }
                if self.unpolished.get() != 0 {
                    crate::polish::move_branch(previous.upgrade(), self.parent());
                }
                if self.inherited.get() != 0 {
                    mark_path(self.parent(), self.inherited.get());
                }
                // Both affected parents are invalidated by edit_children.
                // Moving this branch doesn't invalidate the notification
                // history of unrelated branches in the same frame.
                self.notified.set(0);
                // Handlers may hide the item or move it on, each time from here on. Each parent is told by who gave it the
                // item or took it.
                let was_in = self.joined.replace(false);
                if let Some(p) = old.as_object() {
                    let was_shown = was_in && p.may_be_heard(item::VISIBLE_CHILDREN) && o.stored_flag(item::VISIBLE);
                    edit_children(&p, |c| _ = c.remove(o));
                    update_children_box(&p, Some(o));
                    if was_shown {
                        tell_visible_children(&p);
                    }
                }
                // Its window comes first: who hears that it is visible may ask for it.
                let entered = scene::reparented(o, old.as_object().as_ref());
                let mut joined = None;
                if let Some(p) = self.parent() {
                    if matches!(old, Value::Object(_)) {
                        hide_with_row(o, &p);
                    }
                    // A handler told of what happened so far may have given it this parent itself.
                    if !self.joined.replace(true) {
                        edit_children(&p, |c| c.push(o.clone()));
                        update_children_box(&p, Some(o));
                        joined = Some(p);
                    }
                }
                let settled = settle_visible_of(o, self);
                settle_enabled(o, self);
                if o.is_complete() {
                    crate::attached::reparented(o, old.as_object())
                }
                if (entered || !o.is_complete())
                    && self.inherited.get() & FONT_USED != 0
                    && let Some(moved) = o.engine().provided::<FontsMoved>()
                {
                    moved.0(o)
                }
                if self.inherited.get() & PALETTE_USED != 0 {
                    crate::palette::surroundings_changed(o);
                }
                self.tell(o, Change::Parent);
                // Until it was settled, one that is hidden here could be counted.
                if let Some(p) = joined
                    && p.may_be_heard(item::VISIBLE_CHILDREN)
                    && (settled || o.stored_flag(item::VISIBLE))
                    && self.parent().as_ref() == Some(&p)
                {
                    tell_visible_children(&p);
                }
                crate::animator::attached(o.engine());
            }
            _ => {}
        }
    }

    fn reset(&self, o: &Obj, slot: Slot) -> bool {
        let (w, h) = self.sized.get();
        let wide = match slot {
            item::PALETTE => {
                crate::palette::assign(o, slot, &Value::Undefined);
                return true;
            }
            item::WIDTH => {
                self.sized.set((false, h));
                true
            }
            item::HEIGHT => {
                self.sized.set((w, false));
                false
            }
            _ => return false,
        };
        self.follow_implicit(o, wide);
        true
    }

    fn read(&self, o: &Obj, slot: Slot) -> Value {
        match slot {
            item::DATA => {
                // Whoever reads it now depends on both.
                let _both = (o.get(item::RESOURCES), o.get(item::CHILDREN));
                Value::List(ObjList::late(o, slot, &DATA))
            }
            item::VISIBLE_CHILDREN => {
                let _all = o.get(item::CHILDREN);
                Value::List(ObjList::late(o, slot, &VISIBLE))
            }
            item::TRANSFORM_ORIGIN_POINT => Value::Point(origin(o)),
            item::CHILDREN_RECT => {
                let known = &self.observers().children_box;
                let cached = known.borrow().as_ref().map(|b| b.rect);
                let r = cached.unwrap_or_else(|| {
                    let bounds = ChildrenBox::collect(o);
                    let r = bounds.rect;
                    known.replace(Some(bounds));
                    r
                });
                Value::rect(r)
            }
            item::LEFT => edge(o, Edge::Left),
            item::RIGHT => edge(o, Edge::Right),
            item::HORIZONTAL_CENTER => edge(o, Edge::HorizontalCenter),
            item::TOP => edge(o, Edge::Top),
            item::BOTTOM => edge(o, Edge::Bottom),
            item::VERTICAL_CENTER => edge(o, Edge::VerticalCenter),
            item::BASELINE => edge(o, Edge::Baseline),
            _ => Value::Undefined,
        }
    }

    fn component_list(&self, o: &Obj, slot: Slot) -> Option<ObjList> {
        if slot == item::DATA
            && let Value::List(l) = o.get(item::RESOURCES)
        {
            Some(l)
        } else {
            None
        }
    }

    fn pins(&self, o: &Obj) {
        self.stay(o);
        if o.is_holding() {
            present_children(o).iter().filter(|c| c.is_script_owned()).for_each(|c| state(c).stay(c));
        }
    }

    fn ends(&self, slot: Slot) -> Option<&'static Ends> {
        match slot {
            item::CHILDREN => Some(&Ends::Open { add: add_child, take: |o, c| _ = take_child(o, c) }),
            item::DATA => Some(&Ends::Open { add: add_data, take: take_data }),
            item::RESOURCES => Some(&Ends::Open { add: add_resource, take: take_resource }),
            item::VISIBLE_CHILDREN => Some(&Ends::Fixed),
            _ => None,
        }
    }

    fn append(&self, o: &Obj, slot: Slot, given: &Obj) -> bool {
        match slot {
            item::DATA | item::CHILDREN if is_laid_out(given) => {
                set_parent_item(given, Some(o));
                true
            }
            item::DATA => {
                keep(o, given);
                true
            }
            _ => false,
        }
    }

    fn list_cleared(&self, o: &Obj, slot: Slot, before: &[Obj]) {
        if slot == item::CHILDREN {
            before.iter().filter(|c| parent_item(c).as_ref() == Some(o)).for_each(|c| set_parent_item(c, None));
        }
    }

    fn list_changed(&self, o: &Obj, slot: Slot) {
        if slot == item::STATES && o.is_complete() {
            crate::states::initialize(o);
        }
        if slot == item::TRANSFORM {
            if let Value::List(l) = o.get(slot) {
                l.to_vec().iter().for_each(|t| transform::belong(t, o));
            }
            reach::moved(o);
            if let Some(p) = self.parent() {
                restack(&p);
            }
            crate::flipable::turned(o);
            self.tell(o, Change::Transform);
        }
    }

    fn adopted(&self, o: &Obj, parent: &Obj) {
        // What is set apart finds its owner itself, once its bindings ran.
        if is_laid_out(o) && owner_item(o).is_none() {
            if is_item(parent) {
                set_parent_item(o, Some(parent));
            } else if parent.is_class(&crate::window::WINDOW) {
                set_parent_item(o, parent.obj(crate::window::window::CONTENT_ITEM).as_ref());
            }
        }
    }

    fn complete(&self, o: &Obj) {
        crate::states::initialize(o);
        if self.anchors.get().is_some() {
            anchor_lines::complete(o);
        }
        if self.pending_anchors.take() {
            // One final notification to children already completed before us.
            let pending: SmallVec<[_; 4]> = self
                .watchers
                .borrow()
                .iter()
                .filter_map(|(_, w)| if let Watch::Anchors(a, _) = w { Some(a.clone()) } else { None })
                .collect();
            pending.iter().for_each(anchor_lines::settle_target);
        }
        update_children_box(o, None);
        crate::texture::complete(o);
    }

    fn leaving(&self, o: &Obj) {
        self.tell(o, Change::Destroyed);
        // After destruction handlers, ownership and visual parentage may
        // disagree. Only detach across a live boundary. Inside the dying
        // tree both slots clear on destruction without a parent change.
        if self.parent().is_some_and(|p| !p.is_ending()) {
            show_in(o, None);
        }
        for child in present_children(o) {
            if child.is_ending() {
                continue;
            }
            if ends_with(&child, o) {
                state(&child).visual_parent.take();
            } else {
                set_parent_item(&child, None);
            }
        }
    }

    fn destroyed(&self, o: &Obj) {
        if let Some(s) = self.anchors.get() {
            s.clear(o);
        }
        self.visual_parent.take();
        self.bounds.take();
        self.watchers.take();
        self.content.take();
        self.tree.take();
        if let Some(k) = &mut *self.reach.borrow_mut() {
            k.clear();
        }
    }
}

fn edge(o: &Obj, e: Edge) -> Value {
    Value::Edge(o.downgrade(), e as u8)
}

/// The change signal of a property, for native listeners.
pub const fn changed(slot: Slot) -> SigId {
    SigId::changed(slot)
}

pub(crate) fn register(e: &dux_engine::Engine) {
    e.register("QtQuick", &[], &[("Item", &ITEM)]);
}

#[test]
fn paint_order_keeps_a_stable_snapshot_across_reparenting() {
    let root = crate::fixture::create(
        "import QtQuick
Item { Item {} Item { z: -1 } Item {} Item {} Item {} }",
    );
    let original = children(&root);
    assert!(!focus::is_scope(&original[0]));
    focus::set_scope(&original[0]);
    assert!(focus::is_scope(&original[0]));
    assert!(state(&original[0]).station.get().is_none());
    let order = paint_order(&root);
    assert_eq!(order.len(), 5);
    assert_eq!(order[0], original[1]);
    assert_eq!(order[1], original[0]);
    assert_eq!(order[2..], original[2..]);
    set_parent_item(&original[1], None);
    let now = paint_order(&root);
    assert_eq!(now.len(), 4);
    assert!(!now.spilled());
    assert_eq!(now[..], order[1..]);
}

#[test]
fn plain_items_allocate_optional_state_on_demand() {
    let o = crate::fixture::create("import QtQuick\nItem {}");
    assert!(scene::of(&o).is_none());
    assert!(state(&o).station.get().is_none());
    assert!(state(&o).observers.get().is_none());
    assert!(!o.has_list(item::STATES));
    assert!(children(&o).is_empty());
    assert!(!o.has_list(item::CHILDREN));

    assert!(matches!(o.get(item::STATES), Value::List(_)));
    assert!(o.has_list(item::STATES));
    assert!(matches!(o.get(item::CHILDREN_RECT), Value::Rect(_)));
    assert!(state(&o).observers.get().is_some());
    assert!(state(&o).station.get().is_none());
}

#[test]
fn factory_id_and_resource_list_share_one_component() {
    let o = crate::fixture::create("import QtQuick\nItem { Timer {} Component { id: factory; Item {} } Timer {} }");
    assert_eq!(o.owned_children().len(), 2);
    let factory = o.ctx().unwrap().id_named(dux_engine::Atom::new("factory")).unwrap().unwrap();
    let Value::List(l) = o.get(item::RESOURCES) else { panic!() };
    assert_eq!(l.get(1), Some(factory));
    assert_eq!(o.owned_children().len(), 3);
}

#[test]
fn mapping_does_not_materialize_an_empty_transform_list() {
    let o = crate::fixture::create("import QtQuick\nItem { x: 7 }");
    assert_eq!(to_parent(&o).map(Point::default()), Point::new(7., 0.));
    assert!(!o.has_list(item::TRANSFORM));
}

#[test]
fn sibling_invalidations_share_a_walk_until_the_next_draw() {
    let root = crate::fixture::create(
        "import QtQuick\nItem { Item { Rectangle { width: 1; height: 1 } Rectangle { width: 1; height: 1 } } }",
    );
    let calls = Rc::new(Cell::new(0));
    let count = calls.clone();
    set_root(&root, move || count.set(count.get() + 1));
    let branch = children(&root).remove(0);
    let leaves = children(&branch);
    update(&leaves[0]);
    update(&leaves[1]);
    assert_eq!(calls.get(), 1);
    let first = tree(&root);
    update(&leaves[1]);
    assert_eq!(calls.get(), 2);
    assert!(!Rc::ptr_eq(&first, &tree(&root)));
}

#[test]
fn items_that_draw_nothing_share_a_list() {
    let root = crate::fixture::create("import QtQuick\nItem { Item {} Rectangle { color: \"transparent\" } }");
    let all = children(&root);
    assert!(tree(&root).cmds.is_empty() && Rc::ptr_eq(&tree(&all[0]), &tree(&all[1])));
    let color = all[1].ty().slot(dux_engine::Atom::new("color")).unwrap();
    all[1].set(color, Value::Color(dux_scene::Color::WHITE));
    set_geometry(&all[1], Rect::new(0., 0., 5., 5.));
    assert_eq!((tree(&all[0]).cmds.len(), tree(&all[1]).cmds.len(), tree(&root).cmds.len()), (0, 1, 1));
}

#[test]
fn a_change_during_paint_needs_a_fresh_list() {
    struct Paint;
    impl Visual for Paint {
        fn paint(&self, item: &Obj, list: &mut DisplayList) {
            if item.num(item::WIDTH) == 0. {
                item.set(item::WIDTH, 40.);
            }
            list.cmds.push(Cmd::PopClip);
        }
    }
    let o = crate::fixture::create("import QtQuick\nItem {}");
    set_visual(&o, &Paint);
    let first = tree(&o);
    let next = tree(&o);
    assert!(!Rc::ptr_eq(&first, &next));
    assert!(Rc::ptr_eq(&next, &tree(&o)));
}

#[test]
fn parenting_does_not_run_pending_parent_or_focus_bindings() {
    let o = crate::fixture::create(
        "import QtQuick\nItem {
        Item {
            id: nested
            parent: later.container
            Item { id: child; focus: later.enabled }
        }
        Item { id: later; property Item container: this }
        property bool ok: child.focus && nested.parent === later
    }",
    );
    assert!(o.get_named("ok").unwrap().truthy());
}

#[cfg(test)]
mod placement_tests {
    use super::*;

    fn nested() -> (crate::fixture::Root, Obj, Obj, Obj) {
        let root = crate::fixture::create(
            "import QtQuick
             Item {
                 Item { width: 20; height: 20; scale: 2; Rectangle { width: 10; height: 10 } }
                 Item { Rectangle { width: 10; height: 10 } }
             }",
        );
        let branches = children(&root);
        let a = children(&branches[0]).remove(0);
        let b = children(&branches[1]).remove(0);
        (root, branches[0].clone(), a, b)
    }

    fn alpha(list: &DisplayList, branch: usize) -> f32 {
        let Cmd::Child { list, .. } = &list.cmds[branch] else { panic!() };
        let Cmd::Child { opacity, .. } = list.cmds[0] else { panic!() };
        opacity
    }

    #[test]
    fn branches_relink_without_changing_old_frames() {
        let (root, _, a, b) = nested();
        let first = tree(&root);
        a.set(item::OPACITY, 0.5);
        assert!(state(&root).tree.borrow().as_ref().unwrap().relink.as_ref().unwrap().len() == 1);
        let next = tree(&root);
        assert_eq!(alpha(&first, 0), 1.);
        assert_eq!(alpha(&next, 0), 0.5);
        a.set(item::OPACITY, 0.25);
        b.set(item::OPACITY, 0.75);
        assert_eq!(state(&root).tree.borrow().as_ref().unwrap().relink.as_ref().unwrap().len(), 2);
        let both = tree(&root);
        assert_eq!(alpha(&both, 0), 0.25);
        assert_eq!(alpha(&both, 1), 0.75);
        a.set(item::OPACITY, 0.);
        assert_eq!(tree(&root).cmds.len(), 1);
        a.set(item::OPACITY, 1.);
        assert_eq!(alpha(&tree(&root), 0), 1.);
    }

    #[test]
    fn repaint_relinks_the_ancestors_but_keeps_the_old_drawing() {
        let (root, branch, a, _) = nested();
        let first = tree(&root);
        let before = tree(&a);
        update(&a);
        assert!(state(&root).tree.borrow().as_ref().unwrap().relink.as_ref().unwrap().len() == 1);
        assert!(state(&branch).tree.borrow().as_ref().unwrap().relink.as_ref().unwrap().len() == 1);
        let next = tree(&root);
        assert!(!Rc::ptr_eq(&first, &next));
        assert!(!Rc::ptr_eq(&before, &tree(&a)));
        assert_eq!(alpha(&next, 0), 1.);
    }

    fn drawn_anew(o: &Obj) -> Rc<DisplayList> {
        fn drop_lists(o: &Obj) {
            state(o).tree.take();
            children(o).iter().for_each(drop_lists);
        }
        drop_lists(o);
        tree(o)
    }

    #[test]
    fn moved_children_leave_the_rest_of_the_list() {
        let root = crate::fixture::create(
            r#"import QtQuick
            Item {
                id: root
                width: 100; height: 100
                Rectangle { id: a; width: 10; height: 10; Rectangle { id: inner; width: 5; height: 5 } }
                Rectangle { id: b; width: 10; height: 10 }
                Rectangle { id: c; width: 10; height: 10; clip: true }
                Rectangle { id: d; width: 10; height: 10; z: -1 }
                Rectangle { id: e; width: 10; height: 10 }
                Rectangle { id: f; width: 10; height: 10; layer.enabled: true }
                readonly property var steps: [
                    () => a.x = 3,
                    () => { a.y = 4; inner.x = 1 },
                    () => { inner.color = "red"; a.x = 5; a.y = 6 },
                    () => { a.x = 1; b.x = 1; c.x = 1; d.x = 1 },
                    () => { a.x = 2; b.x = 2; c.x = 2; d.x = 2; e.x = 2 },
                    () => { b.rotation = 20; b.width = 30 },
                    () => { b.width = 40; b.rotation = 10 },
                    () => { a.x = 7; a.visible = false },
                    () => { a.x = 8; b.x = 8 },
                    () => { a.visible = true; a.x = 9 },
                    () => { b.opacity = 0; b.x = 10 },
                    () => b.x = 11,
                    () => { b.opacity = 0.5; c.x = 11 },
                    () => { a.x = 12; a.z = 2 },
                    () => { d.x = 13; d.z = 1 },
                    () => f.x = 14,
                    () => { e.x = 15; e.parent = a },
                    () => { e.x = 16; a.x = 16 },
                    () => { c.x = 17; c.destroy() },
                ]
                function step(n) { steps[n]() }
            }"#,
        );
        tree(&root);
        let a = &children(&root)[0];
        a.set(item::X, 1.0);
        assert!(state(&root).tree.borrow().as_ref().unwrap().relink.as_ref().unwrap()[0].placed);
        for n in 0..19 {
            root.engine().invoke(&root, "step", &[f64::from(n).into()]).unwrap().unwrap();
            let kept = format!("{:#?}", tree(&root));
            assert_eq!(kept, format!("{:#?}", drawn_anew(&root)), "after step {n}");
        }
    }

    #[test]
    fn resize_after_placement_recomputes_transform_origin() {
        let (root, branch, a, _) = nested();
        let _ = tree(&root);
        a.set(item::SCALE, 0.5);
        branch.set(item::WIDTH, 40.);
        assert!(
            matches!(tree(&root).cmds[0], Cmd::Child { transform, .. } if Some(transform) == to_parent(&branch).affine())
        );
    }
}

#[test]
fn parenting_leaves_unread_child_lists_empty() {
    let root = crate::fixture::create("import QtQuick\nItem { visible: false; enabled: false; Item {} }");
    let leaf = children(&root)[0].clone();
    assert!(!leaf.flag(item::VISIBLE));
    assert!(!leaf.flag(item::ENABLED));
    assert!(!leaf.has_list(item::CHILDREN));
}

#[test]
fn new_children_share_the_pending_frame_and_geometry_callbacks_keep_the_old_origin() {
    let root =
        crate::fixture::create("import QtQuick\nItem { Item { x: 3; y: 7; width: 5; height: 9 } Item {} Item {} }");
    let calls = Rc::new(Cell::new(0));
    let count = calls.clone();
    set_root(&root, move || count.set(count.get() + 1));
    let items = children(&root);
    for child in &items[1..] {
        set_parent_item(child, Some(&items[0]));
    }
    assert_eq!(calls.get(), 1);
    let seen = Rc::new(Cell::new(None));
    let old = seen.clone();
    watch(&items[0], move |_, c| {
        if let Change::Geometry(r) = c {
            old.set(Some(r));
        }
    });
    items[0].set(item::WIDTH, 10.);
    assert_eq!(seen.get(), Some(Rect::new(3., 7., 5., 9.)));
    tree(&root);
    update(&items[2]);
    assert_eq!(calls.get(), 2);
}

#[test]
fn native_geometry_sees_the_whole_write_and_nested_moves() {
    let root = crate::fixture::create("import QtQuick\nItem { Item { width: 7; height: 8; x: 1; y: 2 } }");
    let child = children(&root).remove(0);
    assert_eq!(geometry(&child), Rect::new(1., 2., 7., 8.));
    let first = Rc::new(Cell::new(true));
    let enter = first.clone();
    watch(&child, move |o, c| {
        if matches!(c, Change::Geometry(_)) && enter.take() {
            assert_eq!(geometry(o), Rect::new(3., 4., 9., 10.));
            o.set(item::Y, 42.);
        }
    });
    set_geometry(&child, Rect::new(3., 4., 9., 10.));
    assert!(!first.get());
    assert_eq!(geometry(&child), Rect::new(3., 42., 9., 10.));
    child.set(item::WIDTH, f64::NAN);
    assert_eq!(local_rect(&child), Rect::new(0., 0., 9., 10.));
    set_parent_item(&child, None);
    assert!(parent_item(&child).is_none());
}

#[test]
fn destruction_watch_can_move_an_item_before_final_detach() {
    let root = crate::fixture::create("import QtQuick\nItem { Item {} Item {} }");
    let mut items = children(&root);
    let next = items.pop().unwrap();
    let child = items.pop().unwrap();
    set_parent_item(&child, None);
    let target = next.clone();
    watch(&child, move |o, c| {
        if c == Change::Destroyed {
            set_parent_item(o, Some(&target));
            assert_eq!(parent_item(o).as_ref(), Some(&target));
        }
    });
    child.destroy();
    assert!(children(&next).is_empty());
}

#[test]
fn the_next_row_finds_nothing_of_the_last_one() {
    let root = crate::fixture::create(
        "import QtQuick
        Item {
            property var row
            property int again
            onAgainChanged: row = part.createObject(this)
            Component {
                id: part
                Rectangle {
                    property int n: 1
                    width: n * 10; height: n
                    Item { anchors.fill: parent; anchors.margins: n; property int m: n }
                    MouseArea { width: n; hoverEnabled: true; property int m: n }
                    Item { property int m: n; width: m }
                }
            }
        }",
    );
    let mut boxes = Vec::new();
    let slot = |name| root.ty().slot(dux_engine::Atom::new(name)).unwrap();
    for i in 1..7 {
        root.set(slot("again"), i);
        let row = root.obj(slot("row")).unwrap();
        let parts = children(&row);
        assert_eq!(geometry(&parts[0]).x, 1.);
        for (o, anchored, asked) in
            [(&row, false, false), (&parts[0], true, false), (&parts[1], false, true), (&parts[2], false, false)]
        {
            let s = state(o);
            assert_eq!((s.anchors.get().is_some(), s.station.get().is_some()), (anchored, asked));
            assert!(s.visible.get() && s.enabled.get() && o.flag(item::VISIBLE) && s.hidden.get() == 0);
            assert!(!s.focus_scope.get() && s.unpolished.get() < 2);
        }
        assert_eq!(state(&parts[2]).watchers.borrow().len(), 0);
        boxes.push(std::ptr::from_ref(state(&parts[2])));
        // Leaves the most behind that it can.
        parts[2].set(item::VISIBLE, false);
        parts[2].set(item::ENABLED, false);
        hide(&parts[2], true);
        watch(&parts[2], |_, _| ());
        state(&parts[2]).station().hovers.set(true);
        row.destroy();
    }
    assert!(boxes.windows(2).any(|b| b[0] == b[1]), "no state was used again");
}

#[test]
fn a_fitted_size_ends_with_the_next_implicit_one() {
    let o = crate::fixture::create("import QtQuick\nItem { implicitWidth: 10; implicitHeight: 20 }");
    fit(&o, 50., 20.);
    assert_eq!((o.num(item::WIDTH), o.num(item::HEIGHT)), (50., 20.));
    assert!(!has_width(&o) && !has_height(&o));
    set_implicit_size(&o, 30., 40.);
    assert_eq!((o.num(item::WIDTH), o.num(item::HEIGHT)), (30., 40.));
    o.set(item::WIDTH, 60.);
    assert!(has_width(&o) && !has_height(&o));
}

// Not among the cases recorded with Qt, which leaves a stale child in c.
#[test]
fn an_item_moved_on_by_a_handler_is_in_one_place() {
    let o = crate::fixture::create(
        "import QtQuick
Item {
        property string seen
        property bool first: true
        function look() { seen += b.children.length + \" \" + c.children.length + \", \" }
        Item { id: a; Item { id: x }
            onChildrenChanged: if (parent.first && x.parent === b) { parent.first = false; x.parent = c } }
        Item { id: b }
        Item { id: c }
        Component.onCompleted: {
            x.parent = b
            look()
            x.parent = null
            look()
        }
    }",
    );
    assert_eq!(o.get_named("seen").unwrap().to_string(), "0 1, 0 0, ");
}

// Not among the cases recorded with Qt, where the count stays 2.
#[test]
fn an_item_that_leaves_while_it_hides_is_no_visible_child() {
    let o = crate::fixture::create(
        "import QtQuick
Item {
        property int seen: a.visibleChildren.length
        Item { id: a; Item {} Item { id: x; onVisibleChanged: if (!visible) parent = null } }
        Component.onCompleted: x.visible = false
    }",
    );
    assert_eq!(o.get_named("seen").unwrap().to_string(), "1");
}

// Nor these. A row that Qt puts in between never hears that it isn't the last any more, or still believes it. And who
// hides an item or moves it on in a handler leaves Qt's parents with a wrong count, or has them told twice.
#[test]
fn visible_children_are_told_of_when_they_are_in_their_places() {
    let o = crate::fixture::create(
        "import QtQuick
Item {
        property string seen
        function look(what) { seen += what + \"; \" }
        Item { id: column
            function last() { for (let i = visibleChildren.length - 1; i >= 0; i--) if (visibleChildren[i].name) return visibleChildren[i].name }
            Repeater { model: ListModel { id: list } Item { required property string name; property string last: column.last() } }
        }
        function lasts() { return Array.from(column.children, c => c.last ?? \"\").join(\"\") }

        component Told: Item { property int told: 0; property Item next; onVisibleChildrenChanged: told++ }
        Item { id: dark; visible: false; property string both: children.length + \"/\" + visibleChildren.length }
        Told { id: a; onChildrenChanged: if (next) { const i = next; next = null; i.parent = c } Item { id: x; property bool go; onVisibleChanged: if (go) { go = false; parent = b } } }
        Told { id: b } Told { id: c }

        Component.onCompleted: {
            list.append([{ name: \"p\" }, { name: \"q\" }])
            list.insert(0, { name: \"r\" }); list.insert(2, { name: \"s\" })
            look(lasts())
            x.parent = dark; look(dark.both)
            x.parent = a; a.told = 0
            a.next = x; x.parent = b; look([a.told, b.told, c.told])
            x.visible = false; x.parent = a; a.told = b.told = 0
            x.go = true; x.visible = true; look([a.told, b.told])
        }
    }",
    );
    assert_eq!(o.get_named("seen").unwrap().to_string(), "qqqq; 1/0; 1,0,1; 1,1; ");
}

// Qt does these without a word.
#[test]
fn writes_that_a_list_cant_take_are_told_of_and_passed_over() {
    let writes = [
        ("a.children[0] = b", "xy b"),
        ("a.children[0] = null", "xy b"),
        ("a.children[2] = 3", "xy b"),
        ("a.visibleChildren[0] = b", "xy b"),
        ("list[0] = 3", "xy b"),
        ("list.length = 9", "xy b"),
        ("list.unshift(x)", "xy b"),
    ];
    let steps: Vec<_> = writes.iter().map(|(write, _)| format!("{write}; look()")).collect();
    let o = crate::fixture::create(format!(
        "import QtQuick
Item {{
        property list<Rectangle> list: [b]; property string seen
        Item {{ id: a; Item {{ id: x; objectName: \"x\" }} Item {{ id: y; objectName: \"y\" }} }}
        Rectangle {{ id: b; objectName: \"b\" }}
        function names(list) {{ return Array.from(list, o => o.objectName).join(\"\") }}
        function look() {{ seen += names(a.children) + \" \" + names(list) + \",\" }}
        onWidthChanged: {{
{}
        }}
    }}",
        steps.join("\n")
    ));
    let told = Rc::new(Cell::new(0));
    let to = told.clone();
    o.engine().on_warning(move |_| to.set(to.get() + 1));
    o.set(item::WIDTH, Value::from(1.0));
    assert_eq!(o.get_named("seen").unwrap().to_string(), writes.map(|(_, after)| format!("{after},")).concat());
    assert_eq!(told.get(), writes.len());
}

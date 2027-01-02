//! Item metadata and layout direction. No input dispatch lives here.
use crate::{anchor_lines, item};
use dux_engine::{Engine, Native, Obj, Slot, Value, class};
use std::cell::Cell;
use std::rc::Rc;

class! {
    pub ACCESSIBLE "Accessible",mod accessible{
        kind:Kind::Abstract("Accessible is an attached property");
        attached: ACCESS;
        enums{
            "Role"{NoRole = 0, TitleBar = 1, MenuBar = 2, ScrollBar = 3, Grip = 4,
                Sound = 5, Cursor = 6, Caret = 7, AlertMessage = 8, Window = 9,
                Client = 10, PopupMenu = 11, MenuItem = 12, ToolTip = 13, Application = 14,
                Document = 15, Pane = 16, Chart = 17, Dialog = 18, Border = 19,
                Grouping = 20, Separator = 21, ToolBar = 22, StatusBar = 23, Table = 24,
                ColumnHeader = 25, RowHeader = 26, Column = 27, Row = 28, Cell = 29,
                Link = 30, HelpBalloon = 31, Assistant = 32, List = 33, ListItem = 34,
                Tree = 35, TreeItem = 36, PageTab = 37, PropertyPage = 38, Indicator = 39,
                Graphic = 40, StaticText = 41, EditableText = 42, Button = 43, CheckBox = 44,
                RadioButton = 45, ComboBox = 46, ProgressBar = 48, Dial = 49, HotkeyField = 50,
                Slider = 51, SpinBox = 52, Canvas = 53, Animation = 54, Equation = 55,
                ButtonDropDown = 56, ButtonMenu = 57, ButtonDropGrid = 58, Whitespace = 59, PageTabList = 60,
                Clock = 61, Splitter = 62, LayeredPane = 128, Terminal = 129, Desktop = 130,
                Paragraph = 131, WebDocument = 132, Section = 133, Notification = 134, Switch = 135,
                ColorChooser = 1028, Footer = 1038, Form = 1040, Heading = 1044, Note = 1051,
                ComplementaryContent = 1068, BlockQuote = 1073, UserRole = 65535, PushButton = 43}
            "Event" {
                SoundPlayed = 1, Alert = 2, ForegroundChanged = 3, MenuStart = 4, MenuEnd = 5, PopupMenuStart = 6,
                PopupMenuEnd = 7, ContextHelpStart = 12, ContextHelpEnd = 13, DragDropStart = 14, DragDropEnd = 15,
                DialogStart = 16, DialogEnd = 17, ScrollingStart = 18, ScrollingEnd = 19, ScrollingPositionChanged = 20, MenuCommand = 24,
                ActionChanged = 257, ActiveDescendantChanged = 258, AttributeChanged = 259,
                DocumentContentChanged = 260, DocumentLoadComplete = 261, DocumentLoadStopped = 262,
                DocumentReload = 263, HyperlinkEndIndexChanged = 264, HyperlinkNumberOfAnchorsChanged = 265,
                HyperlinkSelectedLinkChanged = 266, HypertextLinkActivated = 267, HypertextLinkSelected = 268,
                HyperlinkStartIndexChanged = 269, HypertextChanged = 270, HypertextNLinksChanged = 271,
                ObjectAttributeChanged = 272, PageChanged = 273, SectionChanged = 274, TableCaptionChanged = 275,
                TableColumnDescriptionChanged = 276, TableColumnHeaderChanged = 277, TableModelChanged = 278,
                TableRowDescriptionChanged = 279, TableRowHeaderChanged = 280, TableSummaryChanged = 281,
                TextAttributeChanged = 282, TextCaretMoved = 283, TextColumnChanged = 285, TextInserted = 286,
                TextRemoved = 287, TextUpdated = 288, TextSelectionChanged = 289, VisibleDataChanged = 290,
                ObjectCreated = 32768, ObjectDestroyed = 32769, ObjectShow = 32770, ObjectHide = 32771,
                ObjectReorder = 32772, Focus = 32773, Selection = 32774, SelectionAdd = 32775,
                SelectionRemove = 32776, SelectionWithin = 32777, StateChanged = 32778, LocationChanged = 32779,
                NameChanged = 32780, DescriptionChanged = 32781, ValueChanged = 32782, ParentChanged = 32783,
                HelpChanged = 32928, DefaultActionChanged = 32944, AcceleratorChanged = 32960,
                InvalidEvent = 32961, Announcement = 32976, IdentifierChanged = 32992, RoleChanged = 32993
            }
            "Attribute" { Custom = 0, Level = 1, Locale = 2, Orientation = 3 }
            "AnnouncementPoliteness"{Polite = 0, Assertive = 1}
        }
    }
}
class! {
    pub ACCESS "QQuickAccessibleAttached",mod access{
        state: |_|Rc::new(crate::access::Said::default());
        props{
            ROLE "role":Ty::Enum("Role"); NAME "name":Ty::String,flag::RESET|flag::ALWAYS;
            DESCRIPTION "description":Ty::String; ID "id":Ty::String; IGNORED "ignored":Ty::Bool;
            LABELLED_BY "labelledBy":Ty::Object("Item"); LABEL_FOR "labelFor":Ty::Object("Item");
            CHECKABLE "checkable":Ty::Bool,flag::ALWAYS; CHECKED "checked":Ty::Bool,flag::ALWAYS;
            EDITABLE "editable":Ty::Bool,flag::ALWAYS;
            EXPANDABLE "expandable":Ty::Bool,flag::ALWAYS; EXPANDED "expanded":Ty::Bool,flag::ALWAYS;
            FOCUSABLE "focusable":Ty::Bool,flag::ALWAYS; FOCUSED "focused":Ty::Bool,flag::ALWAYS;
            MULTI_LINE "multiLine":Ty::Bool,flag::ALWAYS; READ_ONLY "readOnly":Ty::Bool,flag::ALWAYS;
            SELECTED "selected":Ty::Bool,flag::ALWAYS; SELECTABLE "selectable":Ty::Bool,flag::ALWAYS;
            PRESSED "pressed":Ty::Bool,flag::ALWAYS; MIXED "checkStateMixed":Ty::Bool,flag::ALWAYS;
            DEFAULT_BUTTON "defaultButton":Ty::Bool,flag::ALWAYS; PASSWORD "passwordEdit":Ty::Bool,flag::ALWAYS;
            SELECTABLE_TEXT "selectableText":Ty::Bool,flag::ALWAYS; SEARCH "searchEdit":Ty::Bool,flag::ALWAYS;
        }
        signals{
            PRESS "pressAction"; TOGGLE "toggleAction"; INCREASE "increaseAction"; DECREASE "decreaseAction";
            SHOW "showOnScreenAction"; SCROLL_UP "scrollUpAction"; SCROLL_DOWN "scrollDownAction";
            SCROLL_LEFT "scrollLeftAction"; SCROLL_RIGHT "scrollRightAction";
            PREVIOUS_PAGE "previousPageAction"; NEXT_PAGE "nextPageAction";
        }
        methods{
            "announce" => crate::access::announce;
            "stripHtml" => |_, a| Ok(Value::str(crate::access::plain(&a.first().map(Value::text).unwrap_or_default())));
            "setIgnored" => |o, a| {
                o.set(access::IGNORED, a.first().is_some_and(Value::truthy));
                Ok(Value::Undefined)
            };
            // What they tell of is followed without them.
            "valueChanged" => |_, _| Ok(Value::Undefined);
            "cursorPositionChanged" => |_, _| Ok(Value::Undefined);
        }
    }
}
class! {pub ENTER_KEY "EnterKey",mod enter_key{
    kind:Kind::Abstract("EnterKey is an attached property");
    attached:ENTER;
}}
class! {pub ENTER "QQuickEnterKeyAttached",mod enter{
    props{ TYPE "type":Ty::Enum("EnterKeyType"); }
}}
class! {pub LAYOUT_MIRRORING "LayoutMirroring",mod layout_mirroring{
    kind:Kind::Abstract("LayoutMirroring is an attached property");
    attached:MIRROR;
}}
class! {pub MIRROR "QQuickLayoutMirroringAttached",mod mirror{
    state: |_|Rc::new(Mirror::default());
    props{
        ENABLED "enabled":Ty::Bool,flag::RESET|flag::ALWAYS;
        INHERIT "childrenInherit":Ty::Bool;
    }
}}
struct Mirror {
    explicit: Cell<bool>,
}
// Whether there ever was one. Without any, nobody has to go up the tree for it.
thread_local!(static MIRRORS: Cell<bool> = const { Cell::new(false) });
impl Default for Mirror {
    fn default() -> Self {
        MIRRORS.set(true);
        Self { explicit: Cell::new(false) }
    }
}
impl Native for Mirror {
    fn complete(&self, a: &Obj) {
        if let Some(o) = a.parent()
            && item::is_item(&o)
            // The default direction is already reflected in completed children.
            && (a.stored_flag(mirror::ENABLED) || inherited(&o) || item::inherits(&o, item::MIRROR_RESET))
        {
            refresh(&o)
        }
    }
    fn filter(&self, a: &Obj, s: Slot, v: Value) -> Option<Value> {
        if s == mirror::ENABLED {
            self.explicit.set(true);
            if a.get(s).same(&v) {
                return None;
            }
        }
        Some(v)
    }
    fn reset(&self, a: &Obj, s: Slot) -> bool {
        if s != mirror::ENABLED {
            return false;
        }
        self.explicit.set(false);
        // Without an inheriting subtree the next parent update resolves the reset.
        if let Some(o) = a.parent().filter(item::is_item) {
            if a.flag(mirror::INHERIT) {
                refresh(&o)
            } else {
                item::mark_path(Some(o), item::MIRROR_RESET);
            }
        }
        true
    }
    fn changed(&self, a: &Obj, slot: Slot, _: &Value) {
        if let Some(o) = a.parent()
            && item::is_item(&o)
            // childrenInherit changes which ancestor supplies the value.
            // Matching values still resolve an outstanding reset below us.
            && (slot != mirror::INHERIT
                || a.stored_flag(mirror::ENABLED) != inherited(&o)
                || item::inherits(&o, item::MIRROR_RESET))
        {
            refresh(&o)
        }
    }
}
fn inherited(o: &Obj) -> bool {
    from_parent(item::parent_item(o))
}
fn from_parent(mut at: Option<Obj>) -> bool {
    if !MIRRORS.get() {
        return false;
    }
    while let Some(p) = at {
        if let Some(a) = p.attached_if(&MIRROR)
            && a.flag(mirror::INHERIT)
        {
            return a.flag(mirror::ENABLED);
        }
        at = item::parent_item(&p)
    }
    false
}
pub fn mirrored(o: &Obj) -> bool {
    o.attached_if(&MIRROR).map_or_else(|| inherited(o), |a| a.flag(mirror::ENABLED))
}
/// Only explicit left and right alignments follow LayoutMirroring. An
/// implicit alignment keeps following the first strong character.
pub(crate) fn alignment(o: &Obj, value: f64) -> f64 {
    if matches!(value, 1. | 2.) && mirrored(o) { 3. - value } else { value }
}

/// Whether code may run when the item gets a parent that mirrors.
pub(crate) fn hears(o: &Obj) -> bool {
    MIRRORS.get() && o.attached_if(&MIRROR).is_some()
}

fn refresh(o: &Obj) {
    refresh_tree(o, true);
}

pub(crate) fn reparented(o: &Obj, old: Option<Obj>) {
    // Moving a popup between two unmirrored parents leaves every descendant's
    // direction unchanged. Keep their layouts and display lists intact.
    if !MIRRORS.get() || from_parent(old) == inherited(o) {
        return;
    }
    // Bindings such as anchors.fill: parent still refer to the former parent
    // until parentChanged. Mirrors on descendants can be updated immediately.
    refresh_tree(o, false);
}

fn refresh_tree(o: &Obj, update_anchors: bool) {
    crate::polish::request(o);
    if let Some(a) = o.attached_if(&MIRROR)
        && !a.state::<Mirror>().unwrap().explicit.get()
    {
        let value = inherited(o);
        if a.flag(mirror::ENABLED) != value {
            a.set_quiet(mirror::ENABLED, value);
            a.announce(mirror::ENABLED)
        }
    }
    if update_anchors && item::parent_item(o).is_some() && item::state(o).anchors.get().is_some() {
        anchor_lines::own_geometry_changed(o)
    }
    if o.is_class(&crate::text::TEXT) {
        crate::text::mirror_changed(o);
    } else if o.is_class(&crate::field::FIELD) {
        crate::field::mirror_changed(o);
    }
    if let Some(v) = item::visual(o) {
        v.mirrored(o)
    }
    crate::positioners::mirror_changed(o);
    crate::views::view::mirror_changed(o);
    for c in item::children(o) {
        refresh(&c)
    }
}
pub fn register(e: &Engine) {
    e.register(
        "QtQuick",
        &[],
        &[("Accessible", &ACCESSIBLE), ("EnterKey", &ENTER_KEY), ("LayoutMirroring", &LAYOUT_MIRRORING)],
    )
}

#[test]
fn parent_anchors_follow_a_reparented_item() {
    let o = crate::fixture::create(
        "import QtQuick\nItem {
        Item { id: shelf; width: 10; Item { id: icon; anchors.fill: parent } }
        Item { id: slot; width: 20 }
        Component.onCompleted: icon.parent = slot
        property real size: icon.width
    }",
    );
    assert_eq!(o.get_named("size").unwrap().number(), 20.);
}

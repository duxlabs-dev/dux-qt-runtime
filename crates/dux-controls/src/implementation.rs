//! Helpers used by QML control styles. Keep this module separate from public Controls.
use crate::{
    buttons::{ACTION, ICON, act, icon as ic},
    done,
};
use dux_engine::{Atom, Engine, Member, Native, Obj, Slot, Value, class};
use dux_quick::{
    image::{IMAGE, image, image_base},
    item::{self, ITEM, item as i},
    text::TEXT,
};
use dux_scene::Size;
use std::rc::Rc;
const URI: &str = "QtQuick.Controls.impl";
pub fn register(e: &Engine) {
    e.register(
        URI,
        &[],
        &[
            ("ColorImage", &COLOR),
            ("IconImage", &ICON_IMAGE),
            ("IconLabel", &LABEL),
            ("CheckLabel", &CHECK),
            ("MenuItemIconLabel", &MENU),
            ("MnemonicLabel", &MNEMONIC),
            ("PlaceholderText", &PLACEHOLDER),
            ("ItemGroup", &GROUP),
            ("NinePatchImage", &NINE),
            ("ImageSelector", &SELECTOR),
            ("AnimatedImageSelector", &ANIMATED),
            ("NinePatchImageSelector", &PATCH),
            ("TumblerView", &TUMBLER),
            ("PlatformTheme", &THEME),
            ("CopyAction", &COPY),
            ("CutAction", &CUT),
            ("DeleteAction", &DELETE),
            ("PasteAction", &PASTE),
            ("RedoAction", &REDO),
            ("UndoAction", &UNDO),
            ("SelectAllAction", &ALL),
        ],
    );
    for (name, source) in [
        ("ClippedText", include_str!("../qml/ClippedText.qml")),
        ("PaddedRectangle", include_str!("../qml/PaddedRectangle.qml")),
    ] {
        e.register_embedded(URI, name, &format!("qrc:/controls/impl/{name}.qml"), source)
    }
}
class! {COLOR "ColorImage":IMAGE,mod color{
    props{COLOR "color":Ty::Color;DEFAULT "defaultColor":Ty::Color;}
}}
class! {ICON_IMAGE "IconImage":COLOR,mod icon_image{
    state: |_|Rc::new(Icon);
    props{NAME "name":Ty::String;}
}}
/// The picture of its own, or else the theme's of its name.
fn icon_url(icon: &Obj) -> Rc<str> {
    let source = icon.string(ic::SOURCE);
    if source.is_empty() { themed_icon(&icon.string(ic::NAME)).into() } else { source }
}
fn themed_icon(name: &str) -> String {
    if name.is_empty() { String::new() } else { format!("image://icon/{name}") }
}
struct Icon;
impl Native for Icon {
    fn changed(&self, o: &Obj, s: Slot, old: &Value) {
        if s == icon_image::NAME && *o.string(image_base::SOURCE) == *themed_icon(&old.text()) {
            o.set(image_base::SOURCE, themed_icon(&o.string(s)));
        }
    }
}
class! {LABEL "IconLabel":ITEM,mod label{
    state: |_|Rc::new(Label);
    props{
        ICON "icon":Ty::Group(&ICON),flag::FINAL;
        TEXT "text":Ty::String;
        FONT "font":Ty::Font;
        COLOR "color":Ty::Color;
        DISPLAY "display":Ty::Int=>Def::Num(2.);
        SPACING "spacing":Ty::Real;
        MIRRORED "mirrored":Ty::Bool;
        ALIGN "alignment":Ty::Int=>Def::Num(132.);
        TOP "topPadding":Ty::Real;LEFT "leftPadding":Ty::Real;RIGHT "rightPadding":Ty::Real;BOTTOM "bottomPadding":Ty::Real;
        DEFAULT "defaultIconColor":Ty::Color;
    }
    enums{"Display"{IconOnly=0,TextOnly=1,TextBesideIcon=2,TextUnderIcon=3}}
}}
struct Label;
impl Native for Label {
    fn write_group(&self, o: &Obj, slot: Slot, value: &Value) -> bool {
        slot == label::ICON && crate::buttons::copy_icon(o, slot, value)
    }
    fn complete(&self, o: &Obj) {
        let text = crate::child(o, &TEXT);
        let image = crate::child(o, &ICON_IMAGE);
        let icon = o.group(label::ICON).unwrap();
        use dux_quick::text::text as t;
        for (src, dst, pairs) in [
            (o, &text, &[(label::TEXT, t::TEXT), (label::FONT, t::FONT), (label::COLOR, t::COLOR)][..]),
            (&icon, &image, &[(ic::COLOR, color::COLOR)][..]),
        ] {
            for &(from, to) in pairs {
                dst.set(to, src.get(from));
                let w = dst.downgrade();
                src.on(dux_engine::SigId::changed(from), move |src, _| {
                    if let Some(dst) = w.upgrade() {
                        dst.set(to, src.get(from))
                    }
                });
            }
        }
        for (fields, update) in
            [([ic::W, ic::H], request_size as fn(&Obj, &Obj)), ([ic::NAME, ic::SOURCE], show_picture)]
        {
            update(&icon, &image);
            for field in fields {
                let image = image.downgrade();
                icon.on(dux_engine::SigId::changed(field), move |icon, _| {
                    if let Some(image) = image.upgrade() {
                        update(icon, &image)
                    }
                });
            }
        }
        for p in [&text, &image] {
            let weak = o.downgrade();
            item::watch(p, move |_, change| {
                if matches!(change, item::Change::ImplicitWidth | item::Change::ImplicitHeight)
                    && let Some(o) = weak.upgrade()
                {
                    label_layout(&o)
                }
            });
        }
        label_layout(o)
    }
    fn changed(&self, o: &Obj, s: Slot, _: &Value) {
        if o.is_complete() && s >= ITEM.slot_count() {
            label_layout(o)
        }
    }
}
fn request_size(icon: &Obj, image: &Obj) {
    image.set(image::SIZE, Value::IntSize(Size::new(icon.num(ic::W), icon.num(ic::H))))
}
fn show_picture(icon: &Obj, image: &Obj) {
    image.set(image_base::SOURCE, icon_url(icon))
}
fn label_layout(o: &Obj) {
    let children = item::children(o);
    let Some(text) = children.iter().find(|p| p.is_class(&TEXT)) else { return };
    let Some(icon) = children.iter().find(|p| p.is_class(&ICON_IMAGE)) else { return };
    let display = o.num(label::DISPLAY);
    let has_text = display != 0. && !o.string(label::TEXT).is_empty();
    let has_icon = display != 1. && !icon.string(image_base::SOURCE).is_empty();
    text.set(i::VISIBLE, has_text);
    icon.set(i::VISIBLE, has_icon);
    let (tw, th) = if has_text { (text.num(i::IMPLICIT_WIDTH), text.num(i::IMPLICIT_HEIGHT)) } else { (0., 0.) };
    let (iw, ih) = if has_icon { (icon.num(i::IMPLICIT_WIDTH), icon.num(i::IMPLICIT_HEIGHT)) } else { (0., 0.) };
    let gap = if has_icon && has_text { o.num(label::SPACING) } else { 0. };
    let (x, y) = (o.num(label::LEFT), o.num(label::TOP));
    let (w, h) = if display == 3. { (tw.max(iw), th + gap + ih) } else { (tw + gap + iw, th.max(ih)) };
    let reverse = o.flag(label::MIRRORED);
    icon.set(
        i::X,
        x + if display == 3. {
            (w - iw) / 2.
        } else if reverse {
            tw + gap
        } else {
            0.
        },
    );
    icon.set(i::Y, y + if display == 3. { 0. } else { (h - ih) / 2. });
    text.set(
        i::X,
        x + if display == 3. {
            (w - tw) / 2.
        } else if reverse {
            0.
        } else {
            iw + gap
        },
    );
    text.set(i::Y, y + if display == 3. { ih + gap } else { (h - th) / 2. });
    item::set_implicit_size(o, x + w + o.num(label::RIGHT), y + h + o.num(label::BOTTOM));
}
class! {CHECK "CheckLabel":TEXT,mod check{}}
class! {MENU "MenuItemIconLabel":LABEL,mod menu{props{ITEM "menuItem":Ty::Object("MenuItem");}}}
class! {MNEMONIC "MnemonicLabel":TEXT,mod mnemonic{props{SHOW "mnemonicVisible":Ty::Bool=>Def::Bool(true);}}}
class! {PLACEHOLDER "PlaceholderText":TEXT,mod placeholder{
    methods{"updateAlignment"=>|o,_|{
        if let Some(p)=item::parent_item(o) && let Some(a)=p.get_named("horizontalAlignment"){
            o.set(dux_quick::text::text::H_ALIGN,a)
        }
        done()
    };}
}}
class! {GROUP "ItemGroup":ITEM,mod group{state: |_|Rc::new(Group::default());}}
#[derive(Default)]
struct Group(crate::popup::Watches);
impl Native for Group {
    fn complete(&self, o: &Obj) {
        item::watch(o, |o, change| {
            if matches!(change, item::Change::Children) && !o.is_ending() {
                measure_all(o)
            }
        });
        measure_all(o)
    }
    fn changed(&self, o: &Obj, s: Slot, _: &Value) {
        if matches!(s, i::WIDTH | i::HEIGHT) {
            fit(o)
        }
    }
}
/// The children are others than before.
fn measure_all(o: &Obj) {
    let watches = &o.state::<Group>().unwrap().0;
    item::unwatch_all(watches.take());
    for p in item::children(o) {
        let weak = o.downgrade();
        let id = item::watch(&p, move |_, change| {
            if matches!(change, item::Change::ImplicitWidth | item::Change::ImplicitHeight)
                && let Some(o) = weak.upgrade()
            {
                measure(&o)
            }
        });
        watches.borrow_mut().push((p.downgrade(), id))
    }
    measure(o)
}
fn measure(o: &Obj) {
    let largest = |slot| item::children(o).iter().map(|p| p.num(slot)).fold(0f64, f64::max);
    item::set_implicit_size(o, largest(i::IMPLICIT_WIDTH), largest(i::IMPLICIT_HEIGHT));
    fit(o)
}
fn fit(o: &Obj) {
    for p in item::children(o) {
        item::set_size(&p, o.num(i::WIDTH), o.num(i::HEIGHT))
    }
}
class! {NINE "NinePatchImage":IMAGE,mod nine{
    props{
        TOP "topPadding":Ty::Real;LEFT "leftPadding":Ty::Real;RIGHT "rightPadding":Ty::Real;BOTTOM "bottomPadding":Ty::Real;
        TI "topInset":Ty::Real;LI "leftInset":Ty::Real;RI "rightInset":Ty::Real;BI "bottomInset":Ty::Real;
    }
}}
class! {SELECTOR "ImageSelector":dux_engine::builtin::QT_OBJECT,mod selector{
    props{
        SOURCE "source":Ty::Url;
        NAME "name":Ty::String;
        PATH "path":Ty::Url;
        STATES "states":Ty::Var;
        SEP "separator":Ty::String=>Def::Str("-");
        CACHE "cache":Ty::Bool=>Def::Bool(true);
    }
}}
class! {ANIMATED "AnimatedImageSelector":SELECTOR,mod animated{}}
class! {PATCH "NinePatchImageSelector":SELECTOR,mod patch{}}
class! {TUMBLER "TumblerView":ITEM,mod tumbler{
    props{MODEL "model":Ty::Var;DELEGATE "delegate":Ty::Component;PATH "path":Ty::Object("Path");}
}}
class! {THEME "PlatformTheme":dux_engine::builtin::QT_OBJECT,mod theme{
    kind: Kind::Singleton;
    methods{"themeHint"=>|o,a|Ok(theme_hint(o,crate::number(a,0)as i32));}
    enums{
        "DialogType" {
            FileDialog=0, ColorDialog=1, FontDialog=2, MessageDialog=3
        }
        "Font" {
            SystemFont=0, MenuFont=1, MenuBarFont=2, MenuItemFont=3, MessageBoxFont=4, LabelFont=5,
            TipLabelFont=6, StatusBarFont=7, TitleBarFont=8, MdiSubWindowTitleFont=9, DockWidgetTitleFont=10,
            PushButtonFont=11, CheckBoxFont=12, RadioButtonFont=13, ToolButtonFont=14, ItemViewFont=15,
            ListViewFont=16, HeaderViewFont=17, ListBoxFont=18, ComboMenuItemFont=19, ComboLineEditFont=20,
            SmallFont=21, MiniFont=22, FixedFont=23, GroupBoxTitleFont=24, TabButtonFont=25, EditorFont=26,
            NFonts=27
        }
        "KeyboardSchemes" {
            WindowsKeyboardScheme=0, MacKeyboardScheme=1, X11KeyboardScheme=2, KdeKeyboardScheme=3,
            GnomeKeyboardScheme=4, CdeKeyboardScheme=5
        }
        "Palette" {
            SystemPalette=0, ToolTipPalette=1, ToolButtonPalette=2, ButtonPalette=3, CheckBoxPalette=4,
            RadioButtonPalette=5, HeaderPalette=6, ComboBoxPalette=7, ItemViewPalette=8, MessageBoxLabelPalette=9,
            MessageBoxLabelPelette=9, TabBarPalette=10, LabelPalette=11, GroupBoxPalette=12, MenuPalette=13,
            MenuBarPalette=14, TextEditPalette=15, TextLineEditPalette=16, NPalettes=17
        }
        "StandardPixmap" {
            CustomBase=-268435456, TitleBarMenuButton=0, TitleBarMinButton=1, TitleBarMaxButton=2,
            TitleBarCloseButton=3, TitleBarNormalButton=4, TitleBarShadeButton=5, TitleBarUnshadeButton=6,
            TitleBarContextHelpButton=7, DockWidgetCloseButton=8, MessageBoxInformation=9, MessageBoxWarning=10,
            MessageBoxCritical=11, MessageBoxQuestion=12, DesktopIcon=13, TrashIcon=14, ComputerIcon=15,
            DriveFDIcon=16, DriveHDIcon=17, DriveCDIcon=18, DriveDVDIcon=19, DriveNetIcon=20, DirOpenIcon=21,
            DirClosedIcon=22, DirLinkIcon=23, DirLinkOpenIcon=24, FileIcon=25, FileLinkIcon=26,
            ToolBarHorizontalExtensionButton=27, ToolBarVerticalExtensionButton=28, FileDialogStart=29,
            FileDialogEnd=30, FileDialogToParent=31, FileDialogNewFolder=32, FileDialogDetailedView=33,
            FileDialogInfoView=34, FileDialogContentsView=35, FileDialogListView=36, FileDialogBack=37,
            DirIcon=38, DialogOkButton=39, DialogCancelButton=40, DialogHelpButton=41, DialogOpenButton=42,
            DialogSaveButton=43, DialogCloseButton=44, DialogApplyButton=45, DialogResetButton=46,
            DialogDiscardButton=47, DialogYesButton=48, DialogNoButton=49, ArrowUp=50, ArrowDown=51,
            ArrowLeft=52, ArrowRight=53, ArrowBack=54, ArrowForward=55, DirHomeIcon=56, CommandLink=57,
            VistaShield=58, BrowserReload=59, BrowserStop=60, MediaPlay=61, MediaStop=62, MediaPause=63,
            MediaSkipForward=64, MediaSkipBackward=65, MediaSeekForward=66, MediaSeekBackward=67,
            MediaVolume=68, MediaVolumeMuted=69, LineEditClearButton=70, DialogYesToAllButton=71,
            DialogNoToAllButton=72, DialogSaveAllButton=73, DialogAbortButton=74, DialogRetryButton=75,
            DialogIgnoreButton=76, RestoreDefaultsButton=77, TabCloseButton=78, TabScrollLeftButton=79,
            TabScrollRightButton=80, TabScrollUpButton=81, TabScrollDownButton=82, NStandardPixmap=83
        }
        "ThemeHint" {
            CursorFlashTime=0, KeyboardInputInterval=1, MouseDoubleClickInterval=2, StartDragDistance=3,
            StartDragTime=4, KeyboardAutoRepeatRate=5, PasswordMaskDelay=6, StartDragVelocity=7,
            TextCursorWidth=8, DropShadow=9, MaximumScrollBarDragDistance=10, ToolButtonStyle=11,
            ToolBarIconSize=12, ItemViewActivateItemOnSingleClick=13, SystemIconThemeName=14, SystemIconFallbackThemeName=15,
            IconThemeSearchPaths=16, StyleNames=17, WindowAutoPlacement=18, DialogButtonBoxLayout=19,
            DialogButtonBoxButtonsHaveIcons=20, UseFullScreenForPopupMenu=21, KeyboardScheme=22,
            UiEffects=23, SpellCheckUnderlineStyle=24, TabFocusBehavior=25, IconPixmapSizes=26,
            PasswordMaskCharacter=27, DialogSnapToDefaultButton=28, ContextMenuOnMouseRelease=29,
            MousePressAndHoldInterval=30, MouseDoubleClickDistance=31, WheelScrollLines=32, TouchDoubleTapDistance=33,
            ShowShortcutsInContextMenus=34, IconFallbackSearchPaths=35, MouseQuickSelectionThreshold=36,
            InteractiveResizeAcrossScreens=37, ShowDirectoriesFirst=38, PreselectFirstFileInDirectory=39,
            ButtonPressKeys=40, SetFocusOnTouchRelease=41, FlickStartDistance=42, FlickMaximumVelocity=43,
            FlickDeceleration=44, MenuBarFocusOnAltPressRelease=45, MouseCursorTheme=46, MouseCursorSize=47,
            UnderlineShortcut=48, ShowIconsInMenus=49, PreferFileIconFromTheme=50, MenuSelectionWraps=51,
            ScrollSingleStepDistance=52
        }
        "UiEffect" {
            GeneralUiEffect=1, AnimateMenuUiEffect=2, FadeMenuUiEffect=4, AnimateComboUiEffect=8,
            AnimateTooltipUiEffect=16, FadeTooltipUiEffect=32, AnimateToolBoxUiEffect=64, HoverEffect=128
        }
    }
}}
// Public enum values and defaults measured with Qt 6.12 offscreen. Prefer live
// style hints where the host supplies them.
fn theme_hint(o: &Obj, id: i32) -> Value {
    use dux_engine::qt_api::{hints, style_hints};
    let slot = match id {
        0 => hints::CURSOR_FLASH_TIME,
        1 => hints::INPUT_INTERVAL,
        2 => hints::DOUBLE_CLICK,
        3 => hints::DRAG_DISTANCE,
        4 => hints::DRAG_TIME,
        5 => hints::REPEAT_RATE,
        6 => hints::PASSWORD_DELAY,
        7 => hints::DRAG_VELOCITY,
        13 => hints::SINGLE_CLICK,
        27 => hints::PASSWORD_CHAR,
        30 => hints::PRESS_AND_HOLD,
        31 => hints::DOUBLE_DISTANCE,
        32 => hints::WHEEL_LINES,
        33 => hints::TOUCH_DISTANCE,
        34 => hints::SHORTCUTS,
        36 => hints::QUICK_SELECTION,
        41 => hints::FOCUS,
        8 => return 1.into(),
        9 | 18 | 20 | 21 | 28 | 29 | 39 | 45 | 50 => return false.into(),
        10 => return (-1).into(),
        11 | 12 | 19 | 22 | 23 => return 0.into(),
        14 | 15 | 46 => return "".into(),
        16 | 26 | 35 => return Value::Array(Rc::default()),
        17 => return Value::from(vec![Value::from("Fusion")]),
        24 => return 6.into(),
        25 => return 255.into(),
        37 | 38 | 48 | 49 | 51 => return true.into(),
        40 => return Value::from(vec![Value::from(32), Value::from(16842752)]),
        42 => return 15.into(),
        43 => return 2500.into(),
        44 => return 1500.into(),
        47 => return Value::Size(Size::new(16., 16.)),
        52 => return 20.into(),
        _ => return Value::Undefined,
    };
    style_hints(o.engine()).read(slot)
}
macro_rules! edit_action {
    ($name:ident,$label:literal,$m:ident,$text:literal,$method:literal) => {
        class! {$name $label:ACTION,mod $m{state: |_|Rc::new(Edit($text,$method));}}
    };
}
edit_action!(COPY, "CopyAction", copy, "Copy", "copy");
edit_action!(CUT, "CutAction", cut, "Cut", "cut");
edit_action!(PASTE, "PasteAction", paste, "Paste", "paste");
edit_action!(DELETE, "DeleteAction", delete, "Delete", "remove");
edit_action!(UNDO, "UndoAction", undo, "Undo", "undo");
edit_action!(REDO, "RedoAction", redo, "Redo", "redo");
edit_action!(ALL, "SelectAllAction", all, "Select All", "selectAll");
struct Edit(&'static str, &'static str);
impl Native for Edit {
    fn begin(&self, o: &Obj) {
        o.set(act::TEXT, self.0);
        let method = self.1;
        o.on(act::TRIGGERED, move |o, args| {
            let Some(target) = args.first().and_then(Value::as_object).or_else(|| o.parent()) else { return };
            if let Some(Member::Method(m)) = target.member(Atom::new(method)) {
                let mut args = vec![];
                if method == "remove" {
                    for s in ["selectionStart", "selectionEnd"] {
                        args.push(target.get_named(s).unwrap_or_default())
                    }
                }
                if let Err(e) = target.call_method(m, &args) {
                    o.warn(&e.to_string())
                }
            }
        });
    }
}

//! Desktop state is kept in ordinary slots so platform updates invalidate QML bindings.
use crate::{
    Atom, Engine, Error, Native, Obj, Slot, Value,
    builtin::{Level, QT_OBJECT, qt},
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use md5::{Digest, Md5};
use std::cell::Cell;
use std::rc::Rc;

crate::class! {
    pub PLATFORM "Platform": QT_OBJECT, mod platform {
        props {
            OS "os": Ty::String, flag::CONSTANT;
            PLUGIN "pluginName": Ty::String, flag::READONLY;
        }
    }
}
crate::class! {
    /// `Application` of QtQuick and `Qt.application`: two objects over the same state in Qt, one here.
    pub APPLICATION "Application": QT_OBJECT, mod application {
        kind: Kind::Singleton;
        state: |_| Rc::new(Names::default());
        props {
            NAME "name": Ty::String;
            DISPLAY_NAME "displayName": Ty::String, flag::FINAL;
            VERSION "version": Ty::String;
            ORGANIZATION "organization": Ty::String;
            DOMAIN "domain": Ty::String;
            ARGUMENTS "arguments": Ty::Array, flag::READONLY;
            STATE "state": Ty::Int, flag::READONLY | flag::FINAL => Def::Num(2.);
            ACTIVE "active": Ty::Bool, flag::READONLY | flag::FINAL;
            LAYOUT_DIRECTION "layoutDirection": Ty::Int, flag::READONLY | flag::FINAL;
            FONT "font": Ty::Font, flag::READONLY | flag::FINAL;
            MULTIPLE_WINDOWS "supportsMultipleWindows": Ty::Bool, flag::READONLY | flag::FINAL;
            SCREENS "screens": Ty::Array, flag::READONLY | flag::FINAL;
            HINTS "styleHints": Ty::Object("StyleHints"), flag::CONSTANT | flag::FINAL;
        }
        signals { ABOUT_TO_QUIT "aboutToQuit"(); }
        methods {
            "setName(QString)" => |o, a| set_text(o, application::NAME, a);
            "setVersion(QString)" => |o, a| set_text(o, application::VERSION, a);
            "setOrganization(QString)" => |o, a| set_text(o, application::ORGANIZATION, a);
            "setDomain(QString)" => |o, a| set_text(o, application::DOMAIN, a);
        }
    }
}

fn set_text(o: &Obj, slot: Slot, a: &[Value]) -> R {
    o.set(slot, a.first().map(Value::text).unwrap_or_default());
    Ok(Value::Undefined)
}

/// The displayed name is the name until it gets one of its own.
#[derive(Default)]
struct Names {
    own: Cell<bool>,
    following: Cell<bool>,
}

impl Native for Names {
    fn filter(&self, _: &Obj, slot: Slot, value: Value) -> Option<Value> {
        if slot == application::DISPLAY_NAME && !self.following.get() {
            self.own.set(true);
        }
        Some(value)
    }

    fn changed(&self, o: &Obj, slot: Slot, _: &Value) {
        match slot {
            application::NAME if !self.own.get() => {
                self.following.set(true);
                o.set(application::DISPLAY_NAME, o.get(slot));
                self.following.set(false);
            }
            application::STATE => o.set(application::ACTIVE, o.num(slot) == 4.0),
            _ => {}
        }
    }
}

/// A window's title as the desktop shows it: on Linux Qt adds the name that the application gave itself for display.
pub fn window_title(e: &Engine, title: &str) -> String {
    let app = application(e);
    let name = app.string(application::DISPLAY_NAME);
    let own = app.state::<Names>().is_some_and(|n| n.own.get());
    if !cfg!(target_os = "linux") || !own || title.ends_with(&*name) {
        return title.into();
    }
    if title.is_empty() { name.to_string() } else { format!("{title} \u{2014} {name}") }
}

/// Calls `f` when [`window_title`] may give something else for `o`, until [`forget_window_title`].
pub fn on_window_title(o: &Obj, f: fn(&Obj)) -> u64 {
    let weak = o.downgrade();
    application(o.engine()).on(crate::SigId::changed(application::DISPLAY_NAME), move |_, _| {
        if let Some(o) = weak.upgrade().filter(|o| !o.is_ending()) {
            f(&o);
        }
    })
}

pub fn forget_window_title(e: &Engine, watch: u64) {
    application(e).disconnect(watch);
}

crate::class! {
    pub ACCESSIBILITY "AccessibilityHints": QT_OBJECT, mod accessibility {
        props {
            CONTRAST "contrastPreference": Ty::Int, flag::READONLY;
            MOTION "motionPreference": Ty::Int, flag::READONLY;
        }
    }
}
const TAB_TO_ALL: f64 = 255.;
const TAB_TO_TEXT_AND_LISTS: f64 = 3.;

crate::class! {
    pub HINTS "StyleHints": QT_OBJECT, mod hints {
        props {
            COLOR_SCHEME "colorScheme": Ty::Int;
            CURSOR_FLASH_TIME "cursorFlashTime": Ty::Int => Def::Num(1000.);
            DOUBLE_CLICK "mouseDoubleClickInterval": Ty::Int => Def::Num(400.);
            PRESS_AND_HOLD "mousePressAndHoldInterval": Ty::Int => Def::Num(800.);
            DRAG_DISTANCE "startDragDistance": Ty::Int => Def::Num(10.);
            DRAG_TIME "startDragTime": Ty::Int => Def::Num(500.);
            DRAG_VELOCITY "startDragVelocity": Ty::Int;
            REPEAT_RATE "keyboardAutoRepeatRate": Ty::Int => Def::Num(30.);
            REPEAT_RATE_F "keyboardAutoRepeatRateF": Ty::Real => Def::Num(30.);
            INPUT_INTERVAL "keyboardInputInterval": Ty::Int => Def::Num(400.);
            WHEEL_LINES "wheelScrollLines": Ty::Int => Def::Num(3.);
            PASSWORD_DELAY "passwordMaskDelay": Ty::Int;
            PASSWORD_CHAR "passwordMaskCharacter": Ty::String => Def::Str("●");
            SINGLE_CLICK "singleClickActivation": Ty::Bool;
            SHORTCUTS "showShortcutsInContextMenus": Ty::Bool => Def::Bool(true);
            TAB "tabFocusBehavior": Ty::Int => Def::Num(TAB_TO_ALL);
            FULL_SCREEN "showIsFullScreen": Ty::Bool, flag::READONLY;
            MAXIMIZED "showIsMaximized": Ty::Bool, flag::READONLY;
            RTL "useRtlExtensions": Ty::Bool, flag::READONLY;
            HOVER "useHoverEffects": Ty::Bool => Def::Bool(true);
            FOCUS "setFocusOnTouchRelease": Ty::Bool;
            GAMMA "fontSmoothingGamma": Ty::Real => Def::Num(1.7);
            QUICK_SELECTION "mouseQuickSelectionThreshold": Ty::Int => Def::Num(10.);
            DOUBLE_DISTANCE "mouseDoubleClickDistance": Ty::Int => Def::Num(5.);
            TOUCH_DISTANCE "touchDoubleTapDistance": Ty::Int => Def::Num(10.);
            CONTEXT_MENU "contextMenuTrigger": Ty::Int;
            MENU_WRAPS "menuSelectionWraps": Ty::Bool, flag::READONLY => Def::Bool(true);
            TOOL_TIP_DELAY "toolTipWakeUpDelayAsMSec": Ty::Int => Def::Num(700.);
            ACCESSIBILITY "accessibility": Ty::Object("AccessibilityHints"), flag::CONSTANT;
        }
    }
}
pub struct Host(pub fn(&Engine) -> Option<Rc<dyn dux_scene::Platform>>);
fn host(e: &Engine) -> Option<Rc<dyn dux_scene::Platform>> {
    (e.provided::<Host>()?.0)(e)
}
/// Window hosts publish state, font and screens on the returned object.
pub fn application(e: &Engine) -> Obj {
    e.singleton(&e.native_type(&crate::builtin::QT)).unwrap().get(qt::APPLICATION).as_object().unwrap()
}
pub fn platform_info(e: &Engine) -> Obj {
    e.singleton(&e.native_type(&crate::builtin::QT)).unwrap().get(qt::PLATFORM).as_object().unwrap()
}
pub fn style_hints(e: &Engine) -> Obj {
    e.singleton(&e.native_type(&crate::builtin::QT)).unwrap().get(qt::HINTS).as_object().unwrap()
}
/// How far a press moves before it drags.
pub fn drag_distance(e: &Engine) -> f64 {
    style_hints(e).num(hints::DRAG_DISTANCE)
}
/// Refresh after platform installation and when the look of the system changes.
pub fn update(e: &Engine) {
    if let Some(p) = host(e) {
        let hints = style_hints(e);
        let style = p.style_hints();
        for (slot, value) in [
            (hints::DOUBLE_CLICK, Some(p.double_click_ms())),
            (hints::CURSOR_FLASH_TIME, style.cursor_flash_ms),
            (hints::PRESS_AND_HOLD, style.press_and_hold_ms),
            (hints::DRAG_DISTANCE, style.drag_distance),
            (hints::INPUT_INTERVAL, style.keyboard_input_ms),
        ] {
            if let Some(n) = value {
                hints.set(slot, n);
            }
        }
        if let Some(all) = style.tab_to_all {
            hints.set(hints::TAB, if all { TAB_TO_ALL } else { TAB_TO_TEXT_AND_LISTS });
        }
        if let Some(on) = style.menu_wraps {
            hints.set(hints::MENU_WRAPS, on);
        }
        if let Some(asks) = hints.obj(hints::ACCESSIBILITY) {
            asks.set(accessibility::CONTRAST, f64::from(style.more_contrast.unwrap_or_default()));
            asks.set(accessibility::MOTION, f64::from(style.less_motion.unwrap_or_default()));
        }
        if let Some(on) = style.hover_effects {
            hints.set(hints::HOVER, on);
        }
        if let Some(on) = style.menu_shortcuts {
            hints.set(hints::SHORTCUTS, on);
        }
        if let Some(c) = style.password_character {
            hints.set(hints::PASSWORD_CHAR, c.to_string());
        }
        if let Some(hz) = style.keyboard_repeat_hz {
            hints.set_together(&[(hints::REPEAT_RATE, hz.round().into()), (hints::REPEAT_RATE_F, hz.into())]);
        }
        hints.set(
            hints::COLOR_SCHEME,
            match p.dark_mode() {
                Some(true) => 2,
                Some(false) => 1,
                None => 0,
            },
        );
    }
}
pub fn register(q: &Obj) {
    let e = q.engine();
    let platform = Obj::of(e, &PLATFORM);
    platform.set_lasting(true);
    let os = match std::env::consts::OS {
        "macos" => "osx",
        x => x,
    };
    platform.set(platform::OS, Value::str(os));
    platform.set(
        platform::PLUGIN,
        Value::str(
            std::env::var("QT_QPA_PLATFORM")
                .unwrap_or_else(|_| if cfg!(target_os = "macos") { "cocoa".into() } else { "offscreen".into() }),
        ),
    );
    let hints = Obj::of(e, &HINTS);
    let accessibility = Obj::of(e, &ACCESSIBILITY);
    hints.set_lasting(true);
    accessibility.set_lasting(true);
    hints.set(hints::ACCESSIBILITY, accessibility);
    let app = e.singleton(&e.native_type(&APPLICATION)).expect("Application needs nothing to be made");
    app.set(application::HINTS, hints.clone());
    let args: Vec<_> = std::env::args_os().map(|a| Value::str(a.to_string_lossy())).collect();
    let name = std::env::current_exe()
        .ok()
        .and_then(|p| p.file_stem().map(|s| Value::str(s.to_string_lossy())))
        .unwrap_or_default();
    app.set(application::NAME, name);
    app.set(application::ARGUMENTS, Value::from(args));
    // On Linux the locale gives text direction. The application stays left-to-right
    // unless the host supplies a direction, independently of LayoutMirroring.
    #[cfg(not(target_os = "linux"))]
    app.set(
        application::LAYOUT_DIRECTION,
        i32::from(crate::strings::Locale::new(&crate::locale::system()).right_to_left()),
    );
    q.set(qt::PLATFORM, platform);
    q.set(qt::APPLICATION, app);
    q.set(qt::HINTS, hints);
}
type R = Result<Value, Error>;
pub fn open(o: &Obj, a: &[Value]) -> R {
    Ok(Value::Bool(host(o.engine()).is_some_and(|p| a.first().is_some_and(|url| p.open_url(&url.to_string())))))
}
pub fn families(o: &Obj, _: &[Value]) -> R {
    Ok(Value::from(
        host(o.engine())
            .map(|p| p.text().families())
            .unwrap_or_default()
            .into_iter()
            .map(Value::str)
            .collect::<Vec<_>>(),
    ))
}
pub fn md5(_: &Obj, a: &[Value]) -> R {
    Ok(Value::str(format!("{:x}", Md5::digest(a.first().map(Value::to_string).unwrap_or_default().as_bytes()))))
}
pub fn base64(o: &Obj, a: &[Value], encode: bool) -> R {
    let e = o.engine();
    let first = a.first().unwrap_or(&Value::Undefined);
    let wrong = || Error::new("Invalid character");
    let array = match first {
        Value::Js(r) => Some(match (e.js().unpack(r, crate::Ty::Array), e.js().buffer(r)) {
            (Some(Value::Array(v)), _) => v.iter().map(byte).collect::<Option<_>>().ok_or_else(wrong)?,
            (_, bytes) => bytes.unwrap_or_default(),
        }),
        Value::Array(v) => Some(v.iter().map(byte).collect::<Option<_>>().ok_or_else(wrong)?),
        _ => None,
    };
    // An array-like comes back as a buffer.
    let is_text = array.is_none();
    let give = |bytes: &[u8]| {
        if is_text { Value::str(String::from_utf8_lossy(bytes)) } else { e.js().array_buffer(bytes) }
    };
    let bytes = if let Some(bytes) = array {
        bytes
    } else {
        let method = if encode { "btoa" } else { "atob" };
        e.log(Level::Warning,&format!("Qt.{method}(string): This method is deprecated. Its output differs from the common Web API. Use the overloads that take array-likes."));
        first.to_string().into_bytes()
    };
    if encode {
        return Ok(give(STANDARD.encode(bytes).as_bytes()));
    }
    let digits = bytes.iter().take_while(|c| c.is_ascii_alphanumeric() || matches!(c, b'+' | b'/')).count();
    let rest = &bytes[digits..];
    // A list can go without what fills it up to four, but not have it elsewhere.
    let filled = matches!(rest, b"=" | b"==") && bytes.len().is_multiple_of(4);
    if !is_text && !rest.is_empty() && !filled {
        return Err(wrong());
    }
    // What is no digit is passed over, and bits left at the end are lost.
    let (mut decoded, mut held, mut bits) = (Vec::with_capacity(bytes.len() / 4 * 3), 0u32, 0);
    for c in bytes {
        let digit = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => continue,
        };
        held = held << 6 | u32::from(digit);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            decoded.push((held >> bits) as u8);
        }
    }
    Ok(give(&decoded))
}
/// An element of an array as a byte: the number, or a character.
fn byte(v: &Value) -> Option<u8> {
    match v {
        Value::Number(n) if (0. ..256.).contains(n) => Some(*n as u8),
        Value::String(s) => {
            let mut all = s.chars();
            all.next().filter(|_| all.next().is_none())?.try_into().ok()
        }
        _ => None,
    }
}
pub fn enumeration(a: &[Value], op: u8) -> R {
    if a.len() > 2 {
        return Err(Error::new("Too many arguments"));
    }
    let values = match a.first() {
        Some(Value::Type(t)) => t.enum_values(),
        _ => None,
    };
    let values = values.ok_or_else(|| Error::new("TypeError: Invalid first argument, expected enum"))?;
    let key = a.get(1).unwrap_or(&Value::Undefined);
    let unknown = || Error::new("ReferenceError: Invalid second argument, entry is not defined");
    if op == 0 {
        let name = key.as_str().ok_or_else(unknown)?;
        return values.get(Atom::new(name)).map(Value::from).ok_or_else(unknown);
    }
    let names =
        values.iter().filter(|(_, v)| f64::from(*v) == key.number()).map(|(n, _)| Value::String(n.str().into()));
    let names: Vec<Value> = names.collect();
    let last = names.last().cloned().ok_or_else(unknown)?;
    Ok(if op == 2 { Value::from(names) } else { last })
}
pub fn include(o: &Obj, a: &[Value]) -> R {
    let e = o.engine();
    let base = e.js().caller_url().unwrap_or_default();
    if !base.ends_with(".js") {
        return Err(Error::new("Qt.include(): Can only be called from JavaScript files"));
    }
    let url = crate::link::resolve_url(&base, &a.first().map(Value::text).unwrap_or_default());
    let caller = e.js().caller().expect("a script has a context");
    let (status, error) = match e.script(&url, caller.parent()) {
        Ok(Value::Js(r)) => {
            caller.include(e.js().entries(&r));
            (0, Value::Undefined)
        }
        Ok(_) => (0, Value::Undefined),
        Err(err) => (
            if err.thrown.is_some() { 3 } else { 2 },
            err.thrown.clone().map_or_else(|| Value::str(&*err.message), Value::Js),
        ),
    };
    let result = e.js().object(&[
        ("OK", 0.into()),
        ("LOADING", 1.into()),
        ("NETWORK_ERROR", 2.into()),
        ("EXCEPTION", 3.into()),
        ("status", status.into()),
        ("exception", error),
    ]);
    if let Some(cb) = a.get(1) {
        e.call(cb, &Value::Undefined, std::slice::from_ref(&result))?;
    }
    Ok(result)
}

//! Native menus and tray icons.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use dux_scene::{MenuItem, Modifiers, TrayEvent, TrayIcon, without_mnemonic};
use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly, sel};
use objc2_app_kit::{
    NSApplication, NSCellImagePosition, NSControlStateValueOff, NSControlStateValueOn, NSEventMask,
    NSEventModifierFlags, NSEventType, NSImage, NSMenu, NSMenuItem, NSRunningApplication, NSSquareStatusItemLength,
    NSStatusBar, NSStatusItem, NSVariableStatusItemLength,
};
use objc2_foundation::{NSSize, NSString};

use super::ffi::{self, Target};
use super::{image, system};

/// A menu, and what its items report to.
pub(crate) struct Menu {
    pub native: Retained<NSMenu>,
    _target: Retained<Target>,
}

impl Menu {
    pub fn new(mtm: MainThreadMarker, items: &[MenuItem], chosen: impl Fn(u64) + 'static) -> Self {
        let target = Target::new(mtm, move |sender| {
            if let Some(item) = sender.and_then(|s| s.downcast_ref::<NSMenuItem>()) {
                chosen(item.tag() as u64);
            }
        });
        Self { native: build(mtm, items, &target), _target: target }
    }
}

fn build(mtm: MainThreadMarker, items: &[MenuItem], target: &Target) -> Retained<NSMenu> {
    let menu = NSMenu::new(mtm);
    // Or AppKit would grey out what no responder answers for.
    menu.setAutoenablesItems(false);
    for item in items {
        let MenuItem::Action { id, text, enabled, checked, shortcut: keys, children } = item else {
            menu.addItem(&NSMenuItem::separatorItem(mtm));
            continue;
        };
        let native = NSMenuItem::new(mtm);
        native.setTitle(&NSString::from_str(&without_mnemonic(text)));
        native.setEnabled(*enabled);
        native.setTag(*id as isize);
        native.setState(if *checked == Some(true) { NSControlStateValueOn } else { NSControlStateValueOff });
        if let Some((key, held)) = shortcut(keys) {
            native.setKeyEquivalent(&NSString::from_str(&key));
            native.setKeyEquivalentModifierMask(held);
        }
        if children.is_empty() {
            ffi::wire_item(&native, target);
        } else {
            native.setSubmenu(Some(&build(mtm, children, target)));
        }
        menu.addItem(&native);
    }
    menu
}

/// The menu bar of an app that has none of its own. The Edit menu is where AppKit puts dictation and the emoji, the
/// Window menu where it lists the windows and arranges them. Qt has only the first of the three.
pub(crate) fn main_menu(mtm: MainThreadMarker) {
    use NSEventModifierFlags as M;
    let app = NSApplication::sharedApplication(mtm);
    let name = NSRunningApplication::currentApplication().localizedName().map(|n| n.to_string()).unwrap_or_default();
    let command = M::Command;
    let line = || NSMenuItem::separatorItem(mtm);
    let item = |title: &str, action, key: &str, held| ffi::standard_item(mtm, title, action, key, held);
    let menu = |title: &str, items: &[Retained<NSMenuItem>]| {
        let menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &NSString::from_str(title));
        items.iter().for_each(|i| menu.addItem(i));
        menu
    };
    let services = menu("Services", &[]);
    let services_item = NSMenuItem::new(mtm);
    services_item.setTitle(&services.title());
    services_item.setSubmenu(Some(&services));
    let first = menu(
        &name,
        &[
            item(&format!("About {name}"), sel!(orderFrontStandardAboutPanel:), "", M::empty()),
            line(),
            services_item,
            line(),
            item(&format!("Hide {name}"), sel!(hide:), "h", command),
            item("Hide Others", sel!(hideOtherApplications:), "h", command | M::Option),
            item("Show All", sel!(unhideAllApplications:), "", M::empty()),
            line(),
            item(&format!("Quit {name}"), sel!(terminate:), "q", command),
        ],
    );
    let edit = menu(
        "Edit",
        &[
            item("Undo", sel!(undo:), "z", command),
            item("Redo", sel!(redo:), "z", command | M::Shift),
            line(),
            item("Cut", sel!(cut:), "x", command),
            item("Copy", sel!(copy:), "c", command),
            item("Paste", sel!(paste:), "v", command),
            item("Select All", sel!(selectAll:), "a", command),
        ],
    );
    let window = menu(
        "Window",
        &[
            item("Close", sel!(performClose:), "w", command),
            item("Minimize", sel!(performMiniaturize:), "m", command),
            item("Zoom", sel!(performZoom:), "", M::empty()),
            line(),
            item("Bring All to Front", sel!(arrangeInFront:), "", M::empty()),
        ],
    );
    let bar = NSMenu::new(mtm);
    for menu in [&first, &edit, &window] {
        let item = NSMenuItem::new(mtm);
        item.setTitle(&menu.title());
        item.setSubmenu(Some(menu));
        bar.addItem(&item);
    }
    app.setServicesMenu(Some(&services));
    app.setMainMenu(Some(&bar));
    app.setWindowsMenu(Some(&window));
}

/// The key, by Qt's number and with Command, that does what an action of [`main_menu`] does.
pub(crate) fn key_of(action: &str) -> Option<(u32, Modifiers)> {
    let (key, more) = match action {
        "undo:" => ('Z', Modifiers::NONE),
        "redo:" => ('Z', Modifiers::SHIFT),
        "cut:" => ('X', Modifiers::NONE),
        "copy:" => ('C', Modifiers::NONE),
        "paste:" => ('V', Modifiers::NONE),
        "selectAll:" => ('A', Modifiers::NONE),
        "performClose:" => ('W', Modifiers::NONE),
        "performMiniaturize:" => ('M', Modifiers::NONE),
        _ => return None,
    };
    Some((key as u32, Modifiers::CONTROL.with(more)))
}

/// From the portable form of `QKeySequence`, whose Ctrl is Command here and whose Meta is Control.
fn shortcut(text: &str) -> Option<(String, NSEventModifierFlags)> {
    let mut held = NSEventModifierFlags::empty();
    let mut rest = text.trim();
    while let Some((name, after)) = rest.split_once('+').filter(|(_, after)| !after.is_empty()) {
        held |= match name.to_ascii_lowercase().as_str() {
            "ctrl" => NSEventModifierFlags::Command,
            "meta" => NSEventModifierFlags::Control,
            "alt" => NSEventModifierFlags::Option,
            "shift" => NSEventModifierFlags::Shift,
            _ => return None,
        };
        rest = after;
    }
    let named = match rest.to_ascii_lowercase().as_str() {
        "return" | "enter" => '\r',
        "tab" => '\t',
        "space" => ' ',
        "esc" | "escape" => '\u{1b}',
        "backspace" => '\u{8}',
        "up" => '\u{f700}',
        "down" => '\u{f701}',
        "left" => '\u{f702}',
        "right" => '\u{f703}',
        "del" | "delete" => '\u{f728}',
        "home" => '\u{f729}',
        "end" => '\u{f72b}',
        "pgup" | "pageup" => '\u{f72c}',
        "pgdown" | "pagedown" => '\u{f72d}',
        name => {
            let mut chars = name.chars();
            match (chars.next()?, chars.as_str()) {
                (c, "") => c,
                ('f', n) => {
                    n.parse::<u32>().ok().filter(|n| (1..=35).contains(n)).and_then(|n| char::from_u32(0xf703 + n))?
                }
                _ => return None,
            }
        }
    };
    Some((named.into(), held))
}

pub(crate) struct Tray {
    item: Retained<NSStatusItem>,
    _target: Retained<Target>,
    menu: Rc<RefCell<Option<Rc<Menu>>>>,
    clicked: Rc<dyn Fn(TrayEvent)>,
    /// Whether the menu shows and nobody was told that it has gone.
    open: Rc<Cell<bool>>,
}

impl Tray {
    pub fn new(mtm: MainThreadMarker, clicked: impl Fn(TrayEvent) + 'static) -> Self {
        let item = NSStatusBar::systemStatusBar().statusItemWithLength(NSVariableStatusItemLength);
        let menu: Rc<RefCell<Option<Rc<Menu>>>> = Rc::default();
        let (clicked, open): (Rc<dyn Fn(TrayEvent)>, _) = (Rc::new(clicked), Rc::<Cell<bool>>::default());
        let (shown, of, tell, up) = (menu.clone(), item.clone(), clicked.clone(), open.clone());
        let target = Target::new(mtm, move |_| {
            let event = system::app().and_then(|a| a.currentEvent());
            let kind = event.as_ref().map(|e| e.r#type());
            // Held here, since it may be replaced while it is open.
            let menu = shown.borrow().clone();
            tell(match kind {
                Some(NSEventType::RightMouseUp | NSEventType::RightMouseDown) => TrayEvent::MenuRequested,
                Some(NSEventType::OtherMouseUp) => TrayEvent::MiddleClicked,
                Some(NSEventType::LeftMouseUp) if event.is_some_and(|e| e.clickCount() == 2) => {
                    TrayEvent::DoubleClicked
                }
                _ if menu.is_some() => TrayEvent::Opened,
                _ => TrayEvent::Activated,
            });
            if let Some(menu) = menu.filter(|_| kind != Some(NSEventType::OtherMouseUp)) {
                let (of, tell, up) = (of.clone(), tell.clone(), up.clone());
                // The menu takes the release for itself. Opened within a right press, it would leave the button
                // waiting for that, deaf to the next one.
                ffi::soon(mtm, move || {
                    let Some(button) = of.button(mtm) else { return };
                    // A menu set for good would keep the clicks to itself.
                    of.setMenu(Some(&menu.native));
                    tell(TrayEvent::MenuShown);
                    up.set(true);
                    ffi::click(&button);
                    if up.replace(false) {
                        tell(TrayEvent::MenuHidden);
                    }
                    of.setMenu(None);
                });
            }
        });
        if let Some(button) = item.button(mtm) {
            ffi::wire_control(&button, &target);
            button.setImagePosition(NSCellImagePosition::ImageOnly);
        }
        Self { item, _target: target, menu, clicked, open }
    }

    pub fn update(&self, mtm: MainThreadMarker, icon: &TrayIcon, chosen: impl Fn(u64) + 'static) {
        // As Qt: AppKit pads an item of any other length much wider. A wide icon would be cut off, though.
        let square = icon.icon.as_ref().is_none_or(|p| p.width <= p.height);
        self.item.setLength(if square { NSSquareStatusItemLength } else { NSVariableStatusItemLength });
        if let Some(button) = self.item.button(mtm) {
            button.setImage(icon.icon.as_ref().and_then(|p| tray_image(p, icon.template)).as_deref());
            let tip = (!icon.tooltip.is_empty()).then(|| NSString::from_str(&icon.tooltip));
            button.setToolTip(tip.as_deref());
            // A menu opens when the button goes down.
            let sides = if icon.menu.is_empty() {
                NSEventMask::LeftMouseUp | NSEventMask::RightMouseUp
            } else {
                NSEventMask::LeftMouseDown | NSEventMask::RightMouseDown
            };
            button.sendActionOn(sides | NSEventMask::OtherMouseUp);
        }
        let (clicked, open) = (self.clicked.clone(), self.open.clone());
        let chosen = move |item| {
            if open.replace(false) {
                clicked(TrayEvent::MenuHidden);
            }
            chosen(item);
        };
        *self.menu.borrow_mut() = (!icon.menu.is_empty()).then(|| Rc::new(Menu::new(mtm, &icon.menu, chosen)));
    }
}

/// As high as the menu bar's own icons, whatever the size of the pixels.
fn tray_image(p: &dux_scene::Pixels, template: bool) -> Option<Retained<NSImage>> {
    const HEIGHT: f64 = 18.0;
    let size = NSSize::new(HEIGHT * f64::from(p.width) / f64::from(p.height.max(1)), HEIGHT);
    let image = image::image(p, size)?;
    image.setTemplate(template);
    Some(image)
}

impl Drop for Tray {
    fn drop(&mut self) {
        NSStatusBar::systemStatusBar().removeStatusItem(&self.item);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcuts_are_the_macs() {
        use NSEventModifierFlags as M;
        assert_eq!(shortcut("Ctrl+Q").unwrap(), ("q".into(), M::Command));
        assert_eq!(shortcut("Ctrl+Shift++").unwrap(), ("+".into(), M::Command | M::Shift));
        assert_eq!(shortcut("Meta+Alt+F5").unwrap(), ("\u{f708}".into(), M::Control | M::Option));
        assert_eq!(shortcut("Del").unwrap(), ("\u{f728}".into(), M::empty()));
        assert!(shortcut("").is_none() && shortcut("Ctrl+Nope").is_none() && shortcut("F0").is_none());
    }

    #[test]
    fn mnemonics_go() {
        assert_eq!(without_mnemonic("&Save && close"), "Save & close");
    }
}

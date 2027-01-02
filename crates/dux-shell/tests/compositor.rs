//! What a shell asks of its compositor, and what it is told.
mod fake;
use dux_engine::Obj;
use dux_quick::image::{ImageProvider, ImageReply, add_image_provider};
use dux_scene::*;
use fake::{Desk, Fake, config, shell};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

struct Rig {
    desk: Rc<Desk>,
    platform: Rc<Fake>,
    root: Obj,
}
impl Rig {
    fn new(body: &str) -> Self {
        let desk = Desk::new();
        let platform = Fake::new(None, Some(desk.clone()));
        let root = shell(&platform, Default::default(), &format!("import Quickshell.Wayland\n{body}"));
        let rig = Self { desk, platform, root };
        rig.turn();
        rig
    }
    fn turn(&self) {
        self.platform.turn();
        self.root.engine().poll();
    }
    fn run(&self, function: &str) -> String {
        run(&self.root, function)
    }
    fn screens(&self, ids: &[u64]) {
        self.platform.screens.replace(ids.to_vec());
        let host = self.root.engine().provided::<dux_quick::host::Host>().unwrap();
        host.tell(&AppEvent::ScreensChanged);
        self.turn();
    }
}
impl Drop for Rig {
    fn drop(&mut self) {
        self.root.destroy();
        self.root.engine().shut_down();
    }
}
fn run(root: &Obj, function: &str) -> String {
    root.engine().invoke(root, function, &[]).unwrap().unwrap().text().to_string()
}
fn call<A: ?Sized>(f: &std::cell::RefCell<Option<Rc<A>>>) -> Rc<A> {
    f.borrow().clone().unwrap()
}

#[test]
fn another_program_is_asked_for_its_text_when_something_reads_it() {
    let r = Rig::new(
        "ShellRoot {
            property int signals: 0
            Connections { target: Quickshell; function onClipboardTextChanged() { signals++ } }
            function copy() { Quickshell.clipboardText = 'a' }
            function seen() { return signals + Quickshell.clipboardText }
        }",
    );
    let board = &r.platform.board;
    let other = |text: &str| {
        board.text.replace(text.into());
        r.root.engine().provided::<dux_quick::host::Host>().unwrap().tell(&AppEvent::ClipboardChanged);
    };
    r.run("copy");
    other("b");
    // One that hangs would hold up whatever the shell is doing, like opening the launcher.
    assert_eq!(board.asked.get(), 0);
    // What it copied before is copied again.
    r.run("copy");
    assert_eq!(*board.text.borrow(), "a");
    other("b");
    assert_eq!(r.run("seen"), "4b");
}

#[test]
fn a_window_keeps_the_screens_on() {
    let r = Rig::new(
        "ShellRoot {
            FloatingWindow { id: win }
            IdleInhibitor { id: inhibitor; window: win; enabled: true }
            function hide() { win.visible = false }
            function show() { win.visible = true }
            function off() { inhibitor.enabled = false }
        }",
    );
    assert_eq!(r.desk.told(), ["awake 1"]);
    r.run("hide");
    r.turn();
    assert_eq!(r.desk.told(), ["no awake 1"]);
    r.run("show");
    r.turn();
    assert_eq!(r.desk.told(), ["awake 1"]);
    r.run("off");
    assert_eq!(r.desk.told(), ["no awake 1"]);
}

#[test]
fn idling_is_watched() {
    let r = Rig::new(
        "ShellRoot {
            IdleMonitor { id: monitor; timeout: 1.5; respectInhibitors: false }
            function idle() { return monitor.isIdle }
            function longer() { monitor.timeout = 60 }
            function off() { monitor.enabled = false }
        }",
    );
    assert_eq!(r.desk.told(), ["idle 1.5s false"]);
    call(&r.desk.idle)(true);
    assert_eq!(r.run("idle"), "true");
    r.run("longer");
    assert_eq!(r.run("idle"), "false");
    assert_eq!(r.desk.told(), ["no idle 1.5s false", "idle 60s false"]);
    r.run("off");
    assert_eq!(r.desk.told(), ["no idle 60s false"]);
}

#[test]
fn shortcuts_are_the_windows_while_it_has_the_focus() {
    let r = Rig::new(
        "ShellRoot {
            id: root
            property int cancelled
            FloatingWindow { id: win }
            ShortcutInhibitor { id: inhibitor; window: win; enabled: true; onCancelled: root.cancelled++ }
            function state() { return [inhibitor.active, inhibitor.enabled, cancelled].join() }
        }",
    );
    assert_eq!(r.desk.told(), ["shortcuts 1"]);
    call(&r.desk.shortcuts)(true);
    assert_eq!(r.run("state"), "false,true,0");
    let window = r.platform.windows.borrow()[0].clone();
    window.tell(WindowEvent::ActiveChanged(true));
    assert_eq!(r.run("state"), "true,true,0");
    window.tell(WindowEvent::ActiveChanged(false));
    r.turn();
    assert_eq!(r.run("state"), "false,true,0");
    call(&r.desk.shortcuts)(false);
    assert_eq!(r.run("state"), "false,false,1");
    assert_eq!(r.desk.told(), ["no shortcuts 1"]);
}

#[test]
fn late_output_enter_does_not_reactivate_a_window() {
    let r = Rig::new(
        "ShellRoot {
            function state() { return ToplevelManager.activeToplevel?.title ?? 'none' }
        }",
    );
    assert_eq!(r.run("state"), "none");
    let heard = call(&r.desk.managed);
    let mut first = Toplevel { id: 1, title: "First".into(), activated: true, ..Default::default() };
    heard(ToplevelEvent::Changed(first.clone()));
    heard(ToplevelEvent::Changed(Toplevel { id: 2, title: "Second".into(), activated: true, ..Default::default() }));
    assert_eq!(r.run("state"), "Second");
    // A separate done for the first window's output, before its deactivation arrives.
    first.screens.push(1);
    heard(ToplevelEvent::Changed(first.clone()));
    assert_eq!(r.run("state"), "Second");
    first.activated = false;
    heard(ToplevelEvent::Changed(first.clone()));
    assert_eq!(r.run("state"), "Second");
    first.activated = true;
    heard(ToplevelEvent::Changed(first));
    assert_eq!(r.run("state"), "First");
}

#[test]
fn everyones_windows_are_listed() {
    let r = Rig::new(
        "ShellRoot {
            id: root
            property int closed
            FloatingWindow { id: win }
            readonly property var tops: ToplevelManager.toplevels.values
            function first() { return tops[0] }
            function state() {
                return tops.map(t => [t.appId, t.title, t.activated, t.maximized, t.screens.map(s => s.name),
                    t.parent?.title].join('/')).join() + ' ' + (ToplevelManager.activeToplevel?.title ?? 'none')
            }
            function ask() {
                const t = first();
                t.closed.connect(() => root.closed++);
                t.maximized = true;
                t.fullscreenOn(Quickshell.screens[0]);
                t.setRectangle(win, Qt.rect(1, 2, 3, 4));
                t.unsetRectangle();
                t.activate();
                t.close();
                return t.maximized
            }
            function gone() { return closed }
        }",
    );
    assert_eq!(r.run("state"), " none");
    let heard = call(&r.desk.managed);
    let one = Toplevel {
        id: 7,
        app_id: "app".into(),
        title: "One".into(),
        activated: true,
        screens: vec![1],
        ..Default::default()
    };
    heard(ToplevelEvent::Changed(one.clone()));
    heard(ToplevelEvent::Changed(Toplevel { id: 8, title: "Two".into(), parent: Some(7), ..Default::default() }));
    assert_eq!(r.run("state"), "app/One/true/false/DP-1/,/Two/false/false//One One");
    r.desk.told();
    assert_eq!(r.run("ask"), "false");
    let window = "window 1";
    assert_eq!(
        r.desk.told(),
        [
            "7 Maximize(true)".to_string(),
            "7 Fullscreen(true, Some(1))".into(),
            format!("7 Rectangle({window}, Some(Rect {{ x: 1.0, y: 2.0, w: 3.0, h: 4.0 }}))"),
            format!("7 Rectangle({window}, None)"),
            "7 Activate".into(),
            "7 Close".into(),
        ]
    );
    heard(ToplevelEvent::Changed(Toplevel { activated: false, maximized: true, ..one }));
    assert_eq!(r.run("state"), "app/One/false/true/DP-1/,/Two/false/false//One none");
    heard(ToplevelEvent::Closed(7));
    r.turn();
    assert_eq!(r.run("state"), "/Two/false/false// none");
    assert_eq!(r.run("gone"), "1");
}

#[test]
fn windows_to_capture_are_listed() {
    let r = Rig::new(
        "ShellRoot {
            readonly property var tops: ExtToplevelList.toplevels.values
            function state() { return tops.map(t => [t.identifier, t.appId, t.title].join('/')).join() }
        }",
    );
    r.run("state");
    let heard = call(&r.desk.listed);
    let one = Toplevel { id: 3, identifier: "x3".into(), title: "One".into(), ..Default::default() };
    heard(ToplevelEvent::Changed(one.clone()));
    heard(ToplevelEvent::Changed(Toplevel { title: "Uno".into(), ..one }));
    assert_eq!(r.run("state"), "x3//Uno");
    heard(ToplevelEvent::Closed(3));
    assert_eq!(r.run("state"), "");
}

#[test]
fn workspaces_are_listed() {
    let r = Rig::new(
        "import Quickshell.WindowManager
        ShellRoot {
            function state() {
                return WindowManager.windowsets.map(w => [w.name, w.active, w.projection?.screens[0]?.name].join('/')).join()
            }
            function act() { WindowManager.windowsets[0].activate() }
        }",
    );
    r.run("state");
    let groups = vec![WorkspaceGroup { id: 5, screens: vec![1] }];
    let desk = Workspace {
        id: 6,
        name: "Desk".into(),
        group: Some(5),
        active: true,
        can_activate: true,
        ..Default::default()
    };
    call(&r.desk.workspaces)(&Workspaces { groups, workspaces: vec![desk] });
    assert_eq!(r.run("state"), "Desk/true/DP-1");
    r.run("act");
    assert_eq!(r.desk.told(), ["6 Activate"]);
}

#[test]
fn screen_follows_reassignment() {
    let r = Rig::new(
        "import Quickshell.WindowManager
        ShellRoot {
            property var projection: WindowManager.screenProjection(Quickshell.screens[0])
            property string name: projection?.windowsets[0]?.name ?? ''
            function state() { return name }
            function assign() { WindowManager.windowsets[0].setProjection(projection) }
        }",
    );
    assert_eq!(r.run("state"), "");
    let heard = call(&r.desk.workspaces);
    let desk = Workspace { id: 42, name: "Desk".into(), group: Some(1), can_assign: true, ..Default::default() };
    let mut snapshot = Workspaces {
        groups: vec![WorkspaceGroup { id: 1, screens: vec![1] }, WorkspaceGroup { id: 2, screens: vec![] }],
        workspaces: vec![desk],
    };
    heard(&snapshot);
    assert_eq!(r.run("state"), "Desk");
    snapshot.workspaces[0].group = Some(2);
    heard(&snapshot);
    assert_eq!(r.run("state"), "");
    r.run("assign");
    assert_eq!(r.desk.told(), ["42 Assign(1)"]);
}

const LOCKING: &str = "ShellRoot {
    property int changes
    property string sizes
    function set(on) { lock.locked = on }
    function on() { lock.locked = true }
    function off() { lock.locked = false }
    function state() { return [lock.locked, lock.secure, changes].join() }
    WlSessionLock {
        id: lock
        onLockStateChanged: changes++
        WlSessionLockSurface {
            id: pane
            color: 'black'
            Item { anchors.fill: parent; onWidthChanged: sizes = pane.screen.name + ' ' + width }
        }
    }
}";

#[test]
fn a_lock_covers_every_screen() {
    let r = Rig::new(LOCKING);
    assert_eq!(r.run("state"), "false,false,0");
    r.run("on");
    r.turn();
    assert_eq!(r.run("state"), "true,false,1");
    assert_eq!(r.desk.told(), ["lock"]);
    let covered = |r: &Rig| {
        let role = |w: &Rc<fake::Glass>| match w.spec.role {
            WindowRole::Lock { screen } => (screen, w.spec.size.w, w.spec.transparent),
            _ => panic!(),
        };
        r.platform.open_windows().iter().map(role).collect::<Vec<_>>()
    };
    assert_eq!(covered(&r), [(1, 800., false)]);
    call(&r.desk.locked)(LockEvent::Locked);
    assert_eq!(r.run("state"), "true,true,1");
    r.screens(&[1, 2]);
    assert_eq!(covered(&r), [(1, 800., false), (2, 800., false)]);
    r.screens(&[2]);
    assert_eq!(covered(&r), [(2, 800., false)]);
    r.run("off");
    assert_eq!(r.desk.told(), ["unlock"]);
    r.turn();
    assert_eq!(r.run("state"), "false,false,2");
    assert!(covered(&r).is_empty());
}

#[test]
fn a_refused_lock_is_no_lock() {
    let r = Rig::new(LOCKING);
    r.run("on");
    call(&r.desk.locked)(LockEvent::Finished);
    r.turn();
    assert_eq!(r.run("state"), "false,false,2");
    assert!(r.platform.open_windows().is_empty());
    r.desk.refuses.set(true);
    let warned = Rc::new(std::cell::RefCell::new(Vec::new()));
    let said = warned.clone();
    r.root.engine().on_warning(move |e| said.borrow_mut().push(e.to_string()));
    r.run("on");
    r.turn();
    assert_eq!(r.run("state"), "false,false,3");
    assert!(warned.borrow().iter().any(|w| w.contains("Failed to acquire session lock: not now.")), "{warned:?}");
    assert!(r.platform.open_windows().is_empty());
}

#[test]
fn a_reloaded_config_keeps_the_lock() {
    let r = Rig::new(LOCKING);
    r.run("on");
    call(&r.desk.locked)(LockEvent::Locked);
    r.desk.told();
    let source = format!("import Quickshell.Wayland\n{}", LOCKING.replace("id: lock", "id: lock; locked: true"));
    let next = config(&r.platform, Default::default(), &source);
    assert_eq!(run(&next, "state"), "false,false,0");
    dux_shell::reload(&next, Some(&r.root));
    assert_eq!(run(&next, "state"), "true,true,1");
    assert_eq!(r.platform.open_windows().len(), 1);
    r.root.destroy();
    assert_eq!(r.platform.open_windows().len(), 1);
    assert!(r.desk.told().is_empty());
    call(&r.desk.locked)(LockEvent::Finished);
    assert_eq!(run(&next, "state"), "false,false,2");
    assert_eq!(r.desk.told(), ["unlock"]);
    next.destroy();
    next.engine().shut_down();
}

#[test]
fn a_lock_without_surfaces_never_opens_the_session() {
    let r = Rig::new(LOCKING);
    r.run("on");
    call(&r.desk.locked)(LockEvent::Locked);
    r.desk.told();
    let source = "import Quickshell.Wayland
        ShellRoot {
            function state() { return [lock.locked, lock.secure].join() }
            function off() { lock.locked = false }
            WlSessionLock { id: lock; locked: true; surface: Component { Item {} } }
        }";
    let next = config(&r.platform, Default::default(), source);
    let warned = Rc::new(std::cell::RefCell::new(Vec::new()));
    let said = warned.clone();
    next.engine().on_warning(move |e| said.borrow_mut().push(e.to_string()));
    dux_shell::reload(&next, Some(&r.root));
    r.root.destroy();
    assert_eq!(run(&next, "state"), "true,true");
    assert!(warned.borrow().iter().any(|w| w.contains("does not create a WlSessionLockSurface")), "{warned:?}");
    r.platform.screens.replace(vec![1, 2]);
    next.engine().provided::<dux_quick::host::Host>().unwrap().tell(&AppEvent::ScreensChanged);
    r.turn();
    next.engine().poll();
    assert_eq!(run(&next, "state"), "true,true");
    assert!(r.desk.told().is_empty());
    run(&next, "off");
    assert_eq!(r.desk.told(), ["unlock"]);
    next.destroy();
    next.engine().shut_down();
}

#[test]
fn windows_open_as_they_are_written() {
    let r = Rig::new(
        "ShellRoot {
            FloatingWindow { implicitWidth: 1 }
            Scope { FloatingWindow { implicitWidth: 2 } }
            FloatingWindow { implicitWidth: 3; Item { FloatingWindow { implicitWidth: 4 } } }
        }",
    );
    let widths: Vec<_> = r.platform.open_windows().iter().map(|w| w.spec.size.w).collect();
    assert_eq!(widths, [1., 2., 4., 3.]);
}

// Only Linux has panels.
#[cfg(target_os = "linux")]
#[test]
fn a_shown_window_keeps_its_size() {
    let r = Rig::new(
        "ShellRoot {
            FloatingWindow { id: win; implicitWidth: 300; implicitHeight: 200 }
            PanelWindow { id: panel; implicitHeight: 20 }
            function grow() { win.implicitWidth += 50; panel.implicitHeight += 5 }
            function hide() { win.visible = false }
            function sizes() { return [win.width, win.height, panel.height].join() }
        }",
    );
    assert_eq!(r.run("sizes"), "300,200,20");
    r.run("grow");
    assert_eq!(r.run("sizes"), "300,200,25");
    r.run("hide");
    r.turn();
    r.run("grow");
    assert_eq!(r.run("sizes"), "400,200,30");
}

#[cfg(target_os = "linux")]
#[test]
fn titles_have_the_applications_name() {
    let r = Rig::new(
        "ShellRoot {
            FloatingWindow { id: win; title: 'Day' }
            function name() { Qt.application.displayName = 'Calendar' }
            function mine() { win.title = 'My Calendar' }
            function none() { win.title = '' }
        }",
    );
    let window = r.platform.open_windows()[0].clone();
    assert_eq!(window.spec.title, "Day");
    r.run("name");
    r.run("mine");
    r.run("none");
    assert_eq!(*window.titles.borrow(), ["Day \u{2014} Calendar", "My Calendar", "Calendar"]);
}

#[cfg(target_os = "linux")]
#[test]
fn a_window_has_a_scale_of_its_own() {
    let r = Rig::new(
        "ShellRoot {
            PanelWindow { id: win; property var item: Item { parent: win.contentItem } }
            function scale() { return [win.devicePixelRatio, win.item.Window.window.devicePixelRatio].join() }
        }",
    );
    let window = r.platform.open_windows()[0].clone();
    window.scale.set(1.5);
    window.tell(WindowEvent::ScaleChanged(1.5));
    assert_eq!(r.run("scale"), "1.5,1.5");
    r.screens(&[1, 2]);
    r.screens(&[2]);
    assert_eq!(r.run("scale"), "1.5,1.5");
}

#[test]
fn a_canvas_loads_its_pictures_at_their_own_size() {
    #[derive(Default)]
    struct Asked(Mutex<Vec<(String, f64)>>);
    impl ImageProvider for Asked {
        fn request(&self, id: &str, _: Size, scale: f64, _: ImageReply) {
            self.0.lock().unwrap().push((id.into(), scale));
        }
    }
    let r = Rig::new(
        "ShellRoot {
            FloatingWindow {
                Image { id: image }
                Canvas { id: canvas }
            }
            function load() { image.source = 'image://asked/a'; canvas.loadImage('image://asked/b') }
        }",
    );
    let asked = Arc::new(Asked::default());
    add_image_provider(r.root.engine(), "asked", asked.clone());
    let window = r.platform.open_windows()[0].clone();
    window.scale.set(2.);
    window.tell(WindowEvent::ScaleChanged(2.));
    r.run("load");
    let end = Instant::now() + Duration::from_secs(5);
    while asked.0.lock().unwrap().len() < 2 && Instant::now() < end {
        std::thread::yield_now();
    }
    let mut asked = asked.0.lock().unwrap().clone();
    asked.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(asked, [("a".to_owned(), 2.), ("b".to_owned(), 1.)]);
}

#[test]
fn a_window_is_laid_out_before_it_shows() {
    let r = Rig::new(
        "import QtQuick
        ShellRoot {
            FloatingWindow {
                id: win
                visible: false
                implicitHeight: 100 + rows.implicitHeight
                Column { id: rows; Repeater { id: many; model: 1; Item { width: 10; height: 20 } } }
            }
            function show() { many.model = 5; win.visible = true }
            function grow() { many.model = 9; rows.ensurePolished(); return win.implicitHeight }
        }",
    );
    assert!(r.platform.open_windows().is_empty());
    r.run("show");
    let window = r.platform.open_windows()[0].clone();
    assert_eq!(window.spec.size.h, 200.);
    assert_eq!(r.run("grow"), "280");
    assert_eq!(window.size().h, 200.);
}

#[cfg(target_os = "linux")]
#[test]
fn a_panel_from_edge_to_edge_keeps_the_size_it_was_given() {
    let r = Rig::new(
        "ShellRoot {
            PanelWindow { id: bar; implicitHeight: 20; anchors { left: true; right: true } }
            function given() { return [bar.width, bar.height].join() }
            function ask() { bar.implicitWidth = 300; bar.implicitHeight = 30 }
            function part() { bar.anchors.right = false; bar.implicitWidth = 400 }
            function none() { bar.implicitHeight = 0 }
        }",
    );
    r.platform.open_windows()[0].tell(WindowEvent::Resized(Size::new(1920., 20.)));
    r.run("ask");
    assert_eq!(r.run("given"), "1920,30");
    r.run("part");
    assert_eq!(r.run("given"), "1920,30");
    r.platform.open_windows()[0].tell(WindowEvent::Resized(Size::new(400., 30.)));
    r.run("none");
    assert_eq!(r.run("given"), "400,1");
}

#[cfg(target_os = "linux")]
#[test]
fn content_has_only_the_sides_that_were_set_before_its_window() {
    let r = Rig::new(
        "import QtQuick
        ShellRoot {
            FloatingWindow { id: win; visible: false; implicitWidth: 300; Item { id: one; anchors.fill: parent } }
            PanelWindow { id: panel; visible: false; Item { id: two; anchors.fill: parent } }
            function sizes() { return [one.width, one.height, two.width, two.height, win.width, panel.width].join() }
            function show() { win.visible = panel.visible = true }
        }",
    );
    assert_eq!(r.run("sizes"), "300,0,0,0,300,100");
    r.run("show");
    assert_eq!(r.run("sizes"), "300,100,0,0,300,100");
    let layers = |w: &Rc<fake::Glass>| matches!(w.spec.role, WindowRole::Layer(_));
    let panel = r.platform.open_windows().into_iter().find(layers).unwrap();
    panel.tell(WindowEvent::Resized(Size::new(100., 40.)));
    assert_eq!(r.run("sizes"), "300,100,100,40,300,100");
}

#[test]
fn a_dialog_can_start_work_in_the_turn_its_parent_opens() {
    let r = Rig::new(
        "ShellRoot {
            FloatingWindow { id: top; visible: false }
            FloatingWindow { id: child; parentWindow: top; visible: false }
            function open() {
                top.visible = true
                child.visible = true
                return [top.visible, top.backingWindowVisible, child.visible, child.backingWindowVisible].join()
            }
        }",
    );
    assert_eq!(r.run("open"), "true,true,true,true");
}

#[test]
fn a_child_window_waits_for_its_parent() {
    let r = Rig::new(
        "ShellRoot {
            FloatingWindow { id: child; parentWindow: top; title: 'child' }
            FloatingWindow { id: top; visible: false; title: 'top' }
            function show() { top.visible = true }
            function hide() { top.visible = false }
            function shown() { return child.backingWindowVisible }
        }",
    );
    assert!(r.platform.open_windows().is_empty());
    r.run("show");
    r.turn();
    r.turn();
    let windows = r.platform.open_windows();
    assert_eq!(windows.iter().map(|w| w.spec.title.as_str()).collect::<Vec<_>>(), ["top", "child"]);
    let WindowRole::Toplevel { parent } = &windows[1].spec.role else { panic!() };
    assert_eq!(parent.as_ref().map(|p| p.id()), Some(windows[0].id()));
    assert_eq!(r.run("shown"), "true");
    r.run("hide");
    r.turn();
    r.turn();
    assert_eq!(r.run("shown"), "false");
}

#[test]
fn a_waiting_child_can_show_without_its_parent() {
    let r = Rig::new(
        "ShellRoot {
            FloatingWindow { id: top; visible: false }
            FloatingWindow { id: child; parentWindow: top }
            function detach() { child.parentWindow = null }
            function state() { return [child.visible, child.backingWindowVisible].join() }
        }",
    );
    assert_eq!(r.run("state"), "false,false");
    r.run("detach");
    r.turn();
    assert_eq!(r.run("state"), "true,true");
}

#[cfg(target_os = "linux")]
#[test]
fn a_popup_losing_its_parent_while_connecting_stays_closed() {
    let r = Rig::new(
        "ShellRoot {
            id: root
            property string heard: ''
            PanelWindow { id: panel }
            PopupWindow {
                id: menu
                anchor.window: panel
                onWindowConnected: if (!root.heard) panel.visible = false
                onVisibleChanged: root.heard += visible ? 'show ' : 'hide'
                onBackingWindowVisibleChanged: root.heard += backingWindowVisible ? 'up ' : 'down '
                onClosed: root.heard += 'closed '
            }
            function open() { menu.visible = true }
            function show() { panel.visible = true }
            function state() { return [panel.visible, menu.visible, menu.backingWindowVisible, heard].join() }
        }",
    );
    r.run("open");
    r.turn();
    assert_eq!(r.run("state"), "false,false,false,show up down closed hide");
    r.run("show");
    r.turn();
    assert_eq!(r.run("state"), "true,false,false,show up down closed hide");
}

#[cfg(target_os = "linux")]
#[test]
fn a_late_first_frame_does_not_open_a_hidden_panels_popup() {
    let r = Rig::new(
        "ShellRoot {
            PanelWindow { id: panel; visible: false }
            PopupWindow { id: menu; anchor.window: panel; visible: true }
            function cancel() { panel.visible = true; panel.visible = false }
            function state() { return [panel.backingWindowVisible, menu.visible, menu.backingWindowVisible].join() }
        }",
    );
    r.run("cancel");
    r.turn();
    r.turn();
    assert_eq!(r.run("state"), "false,false,false");
}

#[test]
fn windows_hold_the_focus_in_hyprland() {
    let r = Rig::new(
        "import Quickshell.Hyprland
        ShellRoot {
            id: root
            property int cleared
            FloatingWindow { id: one }
            FloatingWindow { id: two; visible: false }
            HyprlandFocusGrab { id: grab; windows: [one, two]; onCleared: root.cleared++ }
            function begin() { grab.active = true }
            function end() { grab.active = false }
            function open() { two.visible = true }
            function state() { return [grab.active, cleared].join() }
        }",
    );
    r.desk.told();
    r.run("begin");
    assert_eq!(r.desk.told(), ["grab", "over [1]"]);
    assert_eq!(r.run("state"), "false,0");
    let heard = call(&r.desk.grabbed);
    heard(true);
    assert_eq!(r.run("state"), "true,0");
    r.run("open");
    r.turn();
    assert_eq!(r.desk.told(), ["over [1, 2]"]);
    heard(false);
    assert_eq!(r.desk.told(), ["no grab"]);
    assert_eq!(r.run("state"), "false,1");
    r.run("begin");
    r.run("end");
    assert_eq!(r.desk.told(), ["grab", "over [1, 2]", "no grab"]);
    heard(true);
    assert_eq!(r.run("state"), "false,1");
}

#[test]
fn a_view_takes_pictures() {
    let r = Rig::new(
        "ShellRoot {
            id: root
            property list<string> log
            property var top: ExtToplevelList.toplevels.values[0] ?? null
            FloatingWindow {
                ScreencopyView {
                    id: view
                    constraintSize: Qt.size(100.5, 100)
                    onHasContentChanged: root.log.push(`content ${hasContent}`)
                    onStopped: root.log.push('stopped')
                }
            }
            function screen() { view.captureSource = Quickshell.screens[0] }
            function window() { view.captureSource = top }
            function managed() { view.captureSource = ToplevelManager.toplevels.values[0] ?? null }
            function nothing() { view.captureSource = root }
            function live() { view.live = true }
            function pointer() { view.paintCursor = true }
            function again() { view.captureFrame() }
            function heard() { return root.log.splice(0).join() }
            function state() {
                const s = view.sourceSize
                return [s, view.implicitWidth, view.implicitHeight, view.captureSource !== null,
                    Screencopy.canCaptureToplevels, Screencopy.canCaptureExtToplevels].join()
            }
        }",
    );
    let frame = |w, h, quarters| {
        let turn = Turn { quarters, mirrored: false };
        call(&r.desk.captured)(CaptureEvent::Frame { size: (w, h), turn })
    };
    assert_eq!(r.run("state"), "QSize(-1, -1),100,100,false,false,true");
    assert_eq!(r.desk.told(), Vec::<String>::new());
    r.run("screen");
    assert_eq!(r.desk.told(), ["Screen(1) false", "next"]);
    frame(400, 200, 0);
    assert_eq!(r.run("heard"), "content true");
    assert_eq!(r.run("state"), "QSize(400, 200),100.5,50.25,true,false,true");
    // On its side.
    frame(400, 200, 1);
    assert_eq!(r.run("heard"), "");
    assert_eq!(r.run("state"), "QSize(200, 400),50,100,true,false,true");
    r.run("live");
    r.run("again");
    assert_eq!(r.desk.told(), ["next", "next"]);
    r.run("pointer");
    assert_eq!(r.desk.told(), ["no capture", "Screen(1) true", "next"]);
    assert_eq!(r.run("heard"), "content false");

    call(&r.desk.listed)(ToplevelEvent::Changed(Toplevel { id: 5, ..Default::default() }));
    r.run("window");
    assert_eq!(r.desk.told(), ["no capture", "Toplevel(5) true", "next"]);
    call(&r.desk.captured)(CaptureEvent::Stopped);
    assert_eq!(r.desk.told(), ["no capture"]);
    assert_eq!(r.run("heard"), "stopped");
    r.run("nothing");
    r.run("window");
    assert_eq!(r.desk.told(), ["Toplevel(5) true", "next"]);
    call(&r.desk.listed)(ToplevelEvent::Closed(5));
    r.turn();
    assert_eq!(r.desk.told(), ["no capture"]);
    assert_eq!(r.run("state"), "QSize(-1, -1),100,100,false,false,true");

    // As in Hyprland.
    r.run("managed");
    r.desk.told();
    call(&r.desk.managed)(ToplevelEvent::Changed(Toplevel { id: 6, ..Default::default() }));
    r.run("managed");
    assert_eq!(r.desk.told(), ["Toplevel(6) true", "next"]);
    call(&r.desk.managed)(ToplevelEvent::Closed(6));
    r.turn();
    assert_eq!(r.desk.told(), ["no capture"]);
}

#[test]
fn a_windows_own_drag_moves_and_tells_what_became_of_it() {
    let r = Rig::new(
        r#"ShellRoot {
            id: root
            property var log: []
            FloatingWindow {
                Item {
                    id: box
                    width: 10; height: 10
                    Drag.dragType: Drag.Automatic
                    Drag.mimeData: { "text/plain": "a" }
                    Drag.onDragFinished: action => root.log.push("finished " + action)
                }
                DropArea {
                    width: 100; height: 100
                    onEntered: d => root.log.push("entered " + d.proposedAction)
                    onDropped: d => d.acceptProposedAction()
                }
            }
            function drag() {
                Qt.callLater(() => root.log.push("returned " + box.Drag.startDrag(Qt.CopyAction | Qt.MoveAction)))
            }
            function told() { return log.splice(0).join() }
        }"#,
    );
    let window = r.platform.windows.borrow()[0].clone();
    let over = |e| window.handler.input(InputEvent::Drop(e));
    let enter = || DropEvent::Enter { pos: Point::new(20., 20.), formats: vec!["text/plain".into()], actions: 3 };
    assert!(over(enter()));
    assert_eq!(r.run("told"), "entered 1");
    over(DropEvent::Leave);

    r.run("drag");
    r.turn();
    assert!(over(enter()));
    assert_eq!(r.run("told"), "entered 2");
    let data = vec![("text/plain".to_string(), b"a".to_vec())];
    assert!(over(DropEvent::Drop { pos: Point::new(20., 20.), data, action: 2 }));
    assert_eq!(window.handler.drop_action(), 2);
    window.tell(WindowEvent::DragFinished(2));
    r.turn();
    assert_eq!(r.run("told"), "finished 2,returned 2");

    r.run("drag");
    r.turn();
    window.tell(WindowEvent::Closed);
    r.turn();
    assert_eq!(r.run("told"), "finished 0,returned 0");
}

#[cfg(target_os = "linux")]
#[test]
fn on_demand_focus_waits_for_each_map_and_for_keyboard_leave() {
    let platform = Fake::new(None, None);
    let panel = fake::with_config(
        &platform,
        dux_shell::ShellConfig { render_control: true, ..Default::default() },
        r#"import Quickshell.Wayland
        PanelWindow {
            visible: false
            WlrLayershell.keyboardFocus: WlrKeyboardFocus.OnDemand
            Component.onCompleted: WlrLayershell.focusOnMap = false
            function showPanel() { visible = true }
            function hidePanel() { visible = false }
            function updateLayer() { margins.top++ }
            function release() { WlrLayershell.releaseKeyboardFocus() }
            function exclusive() { WlrLayershell.keyboardFocus = WlrKeyboardFocus.Exclusive }
        }"#,
    );
    dux_shell::reload(&panel, None);
    for _ in 0..2 {
        run(&panel, "showPanel");
        let w = platform.open_windows().pop().unwrap();
        assert_eq!(w.keyboard.get(), 0);
        // Several engine turns and layer updates can precede the first buffer.
        panel.engine().poll();
        run(&panel, "updateLayer");
        assert_eq!(w.keyboard.get(), 0);
        platform.turn();
        assert_eq!(w.keyboard.get(), 2);
        w.tell(WindowEvent::ActiveChanged(true));
        run(&panel, "release");
        panel.engine().poll();
        run(&panel, "updateLayer");
        assert_eq!(w.keyboard.get(), 0);
        w.tell(WindowEvent::ActiveChanged(false));
        assert_eq!(w.keyboard.get(), 2);
        run(&panel, "hidePanel");
        platform.turn();
    }
    run(&panel, "exclusive");
    run(&panel, "showPanel");
    assert_eq!(platform.open_windows()[0].keyboard.get(), 1);
    panel.destroy();
    panel.engine().shut_down();
}

#[cfg(target_os = "linux")]
#[test]
fn a_new_panel_keeps_the_requested_focus_until_the_keyboard_enters() {
    let r = Rig::new(
        r#"ShellRoot {
            id: root
            property var win
            Component {
                id: make
                PanelWindow {
                    visible: false
                    WlrLayershell.keyboardFocus: WlrKeyboardFocus.Exclusive
                    Item { id: field }
                    function take() { field.forceActiveFocus() }
                    function state() { return [visible, !!field.Window.window, field.focus, field.activeFocus].join() }
                }
            }
            function open() {
                win = make.createObject(root)
                win.visible = true
                win.take()
                return win.state()
            }
            property string deferred
            function schedule() {
                Qt.callLater(() => {
                    open()
                    Qt.callLater(() => { win.take(); deferred = win.state() })
                })
            }
            function read() { return deferred }
            function state() { return win.state() }
        }"#,
    );
    assert_eq!(r.run("open"), "true,false,true,false");
    let windows = r.platform.open_windows();
    assert_eq!(windows.len(), 1);
    assert_eq!(&*windows[0].asked.borrow(), &["show"]);
    r.turn();
    assert_eq!(r.run("state"), "true,true,true,false");
    r.platform.open_windows()[0].tell(WindowEvent::ActiveChanged(true));
    assert_eq!(r.run("state"), "true,true,true,true");
    r.run("schedule");
    r.turn();
    r.turn();
    assert_eq!(r.run("read"), "true,false,true,false");
    assert_eq!(r.run("state"), "true,true,true,false");

    assert_eq!(r.run("open"), "true,false,true,false");
    r.platform.open_windows().last().unwrap().tell(WindowEvent::ActiveChanged(true));
    assert_eq!(r.run("state"), "true,true,true,true");
    r.turn();
    assert_eq!(r.run("state"), "true,true,true,true");
}

#[cfg(target_os = "linux")]
#[test]
fn items_have_a_window_while_theirs_shows() {
    let r = Rig::new(
        r#"ShellRoot {
            id: root
            property var log: []
            component Probe: Item {
                property bool there: Window.window !== null
                property bool known: QsWindow.window !== null
                function state() { return [there, known, visible].join(" ") }
                Component.onCompleted: root.log.push("made " + state())
            }
            FloatingWindow { id: win; Probe { id: inWindow } }
            PanelWindow { id: panel; visible: false; Probe { id: inPanel } }
            function made() { return log.join() }
            function states() { return [inWindow.state(), inPanel.state()].join() }
            function show() { win.visible = panel.visible = true }
            function hide() { win.visible = panel.visible = false }
        }"#,
    );
    assert_eq!(r.run("made"), "made false false true,made false false true");
    assert_eq!(r.run("states"), "true true true,false false true");
    r.run("show");
    r.turn();
    assert_eq!(r.run("states"), "true true true,true true true");
    r.run("hide");
    r.turn();
    assert_eq!(r.run("states"), "true true true,false false false");
    r.run("show");
    r.turn();
    assert_eq!(r.run("states"), "true true true,true true true");
}

#[test]
fn the_window_behind_a_shell_window_knows_its_focus() {
    let r = Rig::new(
        r#"ShellRoot {
            id: root
            property var log: []
            FloatingWindow {
                id: win
                implicitWidth: 30; implicitHeight: 20
                Item {
                    id: first
                    focus: true
                    readonly property var backing: Window.window
                    readonly property Item focused: backing ? backing.activeFocusItem : null
                    onFocusedChanged: root.log.push(focused === first ? "first" : focused === second ? "second" : "none")
                    Connections {
                        target: first.backing
                        function onVisibleChanged() { root.log.push("visible " + first.backing.visible) }
                        function onActiveChanged() { root.log.push("active " + first.backing.active) }
                    }
                }
                Item { id: second }
            }
            function move() { second.forceActiveFocus() }
            function told() { return log.splice(0).join() }
            function sizes() { return [first.backing.width, first.backing.height, first.backing === win].join() }
        }"#,
    );
    assert_eq!(r.run("sizes"), "30,20,false");
    r.run("told");
    let window = r.platform.windows.borrow()[0].clone();
    window.tell(WindowEvent::ActiveChanged(true));
    assert_eq!(r.run("told"), "first,active true");
    r.run("move");
    assert_eq!(r.run("told"), "second");
    window.tell(WindowEvent::ActiveChanged(false));
    r.turn();
    assert_eq!(r.run("told"), "none,active false");
}

#[test]
fn a_popup_shows_with_the_grab_it_has_by_then() {
    let r = Rig::new(
        "ShellRoot {
            FloatingWindow { id: win }
            PopupWindow { id: menu; anchor.window: win; visible: true }
            PopupWindow { id: submenu; anchor.window: menu; visible: true }
            function grab() { menu.grabFocus = true }
            function show(on) { menu.visible = submenu.visible = on }
            function hide() { show(false) }
            function open() { show(true) }
        }",
    );
    let turns = || (0..4).for_each(|_| r.turn());
    let grabs = || {
        let all = r.platform.open_windows().into_iter();
        let popups = all.filter(|w| matches!(w.spec.role, WindowRole::Popup { .. }));
        popups.map(|w| (w.id(), w.grab.get().0)).collect::<Vec<_>>()
    };
    turns();
    let before = grabs();
    assert_eq!(before.iter().map(|(_, on)| *on).collect::<Vec<_>>(), [false, false]);
    r.run("grab");
    assert_eq!(grabs(), before, "while it shows");
    r.run("hide");
    turns();
    r.run("open");
    turns();
    // The same windows, as the second is on the first.
    assert_eq!(grabs(), [(before[0].0, true), (before[1].0, false)]);
}

#[test]
fn a_popup_opens_at_the_size_of_its_new_rows() {
    let r = Rig::new(
        "ShellRoot {
            FloatingWindow { id: win }
            PopupWindow {
                id: menu
                anchor.window: win
                implicitWidth: column.implicitWidth
                implicitHeight: column.implicitHeight
                Column {
                    id: column
                    spacing: 4
                    Repeater {
                        id: rows
                        model: 0
                        Item { width: 180; height: 40 }
                    }
                }
            }
            function open() {
                rows.model = 3
                menu.visible = true
            }
        }",
    );
    r.run("open");
    let windows = r.platform.open_windows();
    let popup = windows.iter().find(|w| matches!(w.spec.role, WindowRole::Popup { .. })).unwrap();
    assert_eq!(popup.spec.size, Size::new(180., 128.));
}

#[test]
fn a_list_in_a_newly_loaded_popup_positions_before_its_first_frame() {
    let make = || {
        Rig::new(
        "ShellRoot {
            FloatingWindow { id: win }
            Loader {
                id: loader
                active: false
                sourceComponent: PopupWindow {
                    id: menu
                    anchor.window: win
                    implicitWidth: 200
                    implicitHeight: 380
                    ListView {
                        id: list
                        model: 12
                        spacing: 2
                        delegate: Item { width: 200; height: 36 }
                        onOriginYChanged: contentY = originY
                    }
                    function open() {
                        list.width = 200
                        list.height = 380
                        menu.visible = true
                        list.positionViewAtIndex(3, ListView.Beginning)
                        list.positionViewAtIndex(3, ListView.Contain)
                    }
                    function state() {
                        return [visible, backingWindowVisible, !!list.itemAtIndex(3), list.originY, list.contentY].join()
                    }
                }
            }
            function open() {
                loader.active = true
                loader.item.open()
                return state()
            }
            function cancel() { loader.item.visible = false }
            function state() { return loader.item.state() }
        }",
    )
    };
    let r = make();
    assert_eq!(r.run("open"), "true,false,false,0,0");
    r.turn();
    dux_quick::polish::flush(r.root.engine());
    assert_eq!(r.run("state"), "true,true,true,-114,-114");
    let cancelled = make();
    cancelled.run("open");
    cancelled.run("cancel");
    cancelled.turn();
    assert_eq!(cancelled.platform.open_windows().len(), 1);
}

#[test]
fn positioning_a_popup_list_depends_on_when_it_was_created() {
    let body = "ShellRoot {
        FloatingWindow { id: win; implicitWidth: 500; implicitHeight: 500 }
        Loader {
            id: loader
            active: EARLY
            sourceComponent: PopupWindow {
                id: menu
                anchor.window: win
                implicitWidth: 300
                implicitHeight: 200
                ListView {
                    id: rows
                    model: 40
                    spacing: 2
                    delegate: Item { width: 200; height: 24 }
                    onOriginYChanged: contentY = originY
                }
                function open() {
                    rows.width = 250
                    rows.height = 180
                    menu.visible = true
                    rows.positionViewAtIndex(12, ListView.MODE)
                }
                function state() { return [rows.contentY, rows.originY, rows.itemAtIndex(12)?.y].join() }
            }
        }
        function open() { loader.active = true; loader.item.open() }
        function state() { return loader.item.state() }
    }";
    for (mode, y) in
        [("Beginning", 312), ("Center", 234), ("End", 156), ("Visible", 156), ("Contain", 156), ("SnapPosition", 312)]
    {
        for (early, expected) in [(true, format!("{y},0,312")), (false, "-312,-312,0".into())] {
            let r = Rig::new(&body.replace("MODE", mode).replace("EARLY", &early.to_string()));
            r.run("open");
            r.turn();
            dux_quick::polish::flush(r.root.engine());
            assert_eq!(r.run("state"), expected, "{mode}, early {early}");
        }
    }
}

#[test]
fn a_popup_finds_its_window_through_its_item() {
    let r = Rig::new(
        r#"ShellRoot {
            FloatingWindow {
                Item { id: spot; x: 10; y: 5; width: 20; height: 8 }
                PopupWindow { id: menu; visible: true; anchor.item: spot }
            }
            function parent() { return String(menu.parentWindow !== null) }
        }"#,
    );
    let windows = r.platform.open_windows();
    let popup = windows.iter().find_map(|w| match &w.spec.role {
        WindowRole::Popup { anchor, .. } => Some(anchor.rect),
        _ => None,
    });
    assert_eq!(popup, Some(dux_scene::Rect::new(10., 5., 20., 8.)));
    assert_eq!(r.run("parent"), "true");
}

#[test]
fn popups_close_for_good_with_what_they_opened_from() {
    let r = Rig::new(
        r#"ShellRoot {
            FloatingWindow {
                id: win
                PopupWindow {
                    id: menu; visible: true; anchor.window: win
                    PopupWindow { id: more; visible: true; anchor.window: menu }
                }
            }
            function show() { win.visible = true }
            function hide() { win.visible = false }
            function shown() { return [win, menu, more].map(w => w.backingWindowVisible).join() }
            function state() { return [win.visible, menu.visible, more.visible].join() }
        }"#,
    );
    let turned = |function| {
        r.run(function);
        // One for each window of the chain, and one for what the last tells.
        (0..4).for_each(|_| r.turn());
        r.run("shown")
    };
    assert_eq!(turned("show"), "true,true,true");
    assert_eq!(turned("hide"), "false,false,false");
    assert_eq!(turned("show"), "true,true,true");
    let window = r.platform.open_windows()[0].clone();
    window.handler.event(WindowEvent::CloseRequested);
    r.turn();
    assert_eq!(r.run("state"), "false,false,false");
    assert_eq!(turned("show"), "true,false,false");
    assert_eq!(r.run("state"), "true,false,false");
}

/// As recorded with Quickshell on Qt 6.12.1 under Sway: `visible` is what shows, both properties say so before either is
/// told, and what a window takes along is told between them.
#[cfg(target_os = "linux")]
#[test]
fn visible_tells_what_shows() {
    let r = Rig::new(
        r#"ShellRoot {
            id: root
            property string heard: ""
            component Told: Connections {
                property string n
                function say(what) { root.heard += `${n} ${what} ${target.visible} ${target.backingWindowVisible}, ` }
                function onVisibleChanged() { say("visible") }
                function onBackingWindowVisibleChanged() { say("backing") }
                function onWindowConnected() { say("connected") }
            }
            PanelWindow { id: p; visible: false }
            PopupWindow { id: q; visible: true; anchor.window: p }
            Told { n: "p"; target: p }
            Told { n: "q"; target: q }
            function show() { p.visible = true }
            function hide() { p.visible = false }
            function hidePopup() { q.visible = false }
            function showPopup() { q.visible = true }
            function take() { const h = heard; heard = ""; return h + p.visible + " " + q.visible }
        }"#,
    );
    let heard = |function: &str| {
        r.run(function);
        (0..4).for_each(|_| r.turn());
        r.run("take")
    };
    let shows = |n: &str| format!("{n} connected false false, {n} visible true true, {n} backing true true, ");
    assert_eq!(r.run("take"), "false false");
    // Qt opens the popup before the panel is there for the compositor, which closes it again.
    let both = format!("{}{}true true", shows("p"), shows("q"));
    assert_eq!(heard("show"), both);
    let hidden = "p visible false false, q visible false false, q backing false false, p backing false false, ";
    assert_eq!(heard("hide"), format!("{hidden}false false"));
    assert_eq!(heard("show"), both);
    assert_eq!(heard("hide"), format!("{hidden}false false"));
    assert_eq!(heard("hidePopup"), "false false");
    assert_eq!(heard("show"), format!("{}true false", shows("p")));
    assert_eq!(heard("hide"), "p visible false false, p backing false false, false false");
    assert_eq!(heard("showPopup"), "false false");
    assert_eq!(heard("show"), both);
}

#[test]
fn a_window_opens_without_the_frame_its_content_took_away() {
    let r = Rig::new(
        "FloatingWindow {
            id: win
            Item {
                readonly property var backing: Window.window
                onBackingChanged: if (backing) backing.flags = backing.flags | Qt.FramelessWindowHint
            }
            function frame() { win.contentItem.Window.window.flags = Qt.Window }
        }",
    );
    let window = r.platform.open_windows()[0].clone();
    assert!(!window.framed.get());
    r.run("frame");
    assert!(window.framed.get());
}

#[test]
fn a_window_of_a_window_opens_after_it() {
    let rig = Rig::new(
        "ShellRoot { Window { visible: true; width: 90; height: 90; title: 'below'
            Window { visible: true; width: 40; height: 40; title: 'above' } } }",
    );
    let sizes: Vec<_> = rig.platform.open_windows().iter().map(|w| w.spec.size.w).collect();
    assert_eq!(sizes, [90.0, 40.0]);
}

#[test]
fn a_config_without_frames_still_asks_the_compositor_for_one() {
    let platform = Fake::new(None, None);
    let env = [("QT_WAYLAND_DISABLE_WINDOWDECORATION", "1")].into_iter().collect();
    let _root = shell(&platform, env, "FloatingWindow {}");
    platform.turn();
    let spec = &platform.open_windows()[0].spec;
    assert!(spec.decorations && !spec.own_frame);
}

#[test]
#[cfg(target_os = "linux")]
fn the_compositor_places_a_panel_without_an_explicit_screen() {
    let r = Rig::new(
        "ShellRoot {
            PanelWindow { id: panel; visible: false }
            function show() { panel.visible = true; return panel.screen.name }
            function pin() { panel.visible = false; panel.screen = Quickshell.screens[0]; panel.visible = true }
        }",
    );
    r.screens(&[1, 2]);
    assert_eq!(r.run("show"), "DP-1");
    let windows = r.platform.open_windows();
    assert_eq!(windows[0].spec.screen, None);
    windows[0].asked.take();
    r.run("pin");
    assert_eq!(*windows[0].asked.borrow(), ["hide", "Some(1)", "show"]);
}

#[test]
#[cfg(target_os = "linux")]
fn a_panel_can_release_the_keyboard_when_its_screen_disappears() {
    let r = Rig::new(
        "ShellRoot {
            PanelWindow {
                id: panel
                visible: false
                WlrLayershell.keyboardFocus: WlrKeyboardFocus.Exclusive
            }
            readonly property var outputs: Quickshell.screens
            onOutputsChanged: {
                if (!panel.visible || outputs.includes(panel.screen))
                    return
                panel.visible = false
                if (outputs.length > 1)
                    panel.screen = outputs[1]
            }
            function show() { panel.screen = outputs[1]; panel.visible = true }
            function screenName() { return panel.screen.name }
        }",
    );
    r.screens(&[1, 2]);
    r.run("show");
    let windows = r.platform.open_windows();
    windows[0].tell(WindowEvent::ScreenChanged(Some(2)));
    windows[0].asked.take();
    r.screens(&[1]);
    assert_eq!(windows[0].asked.take(), ["hide", "Some(1)"]);
    assert_eq!(r.run("screenName"), "DP-1");

    r.screens(&[1, 2, 3]);
    r.run("show");
    windows[0].asked.take();
    r.screens(&[1, 3]);
    assert_eq!(windows[0].asked.take(), ["hide", "Some(3)"]);
    assert_eq!(r.run("screenName"), "DP-3");
}

#[test]
#[cfg(target_os = "linux")]
fn a_panel_goes_to_the_screen_it_is_given() {
    let r = Rig::new(
        r#"ShellRoot {
            id: root
            property string heard: ""
            property var on: Quickshell.screens[0]
            PanelWindow {
                id: p
                visible: false
                screen: root.on
                onVisibleChanged: root.heard += visible + " "
                onClosed: root.heard += "closed "
            }
            function show() { p.visible = true }
            function hide() { p.visible = false }
            function other() { on = Quickshell.screens[on === Quickshell.screens[0] ? 1 : 0] }
            function take() { const h = heard; heard = ""; return h + p.visible + " " + p.screen.name }
        }"#,
    );
    let heard = |function: &str| {
        r.run(function);
        (0..4).for_each(|_| r.turn());
        r.run("take")
    };
    r.screens(&[1, 2]);
    assert_eq!(heard("show"), "true true DP-1");
    let windows = r.platform.open_windows();
    let asked = || windows[0].asked.take().join(" ");
    assert_eq!(windows[0].spec.screen, Some(1));
    asked();
    // Hidden, it goes there with the next show.
    assert_eq!(heard("hide"), "false false DP-1");
    assert_eq!(heard("other"), "false DP-2");
    assert_eq!(heard("show"), "true true DP-2");
    assert_eq!(asked(), "hide Some(2) show");
    // Moving a visible panel remaps it without closing it.
    assert_eq!(heard("other"), "false true true DP-1");
    assert_eq!(asked(), "hide Some(1) show");
    // Where the compositor says it is, it stays.
    windows[0].tell(WindowEvent::ScreenChanged(Some(2)));
    r.turn();
    assert_eq!(r.run("take"), "true DP-2");
    assert_eq!(asked(), "");
    assert_eq!(r.platform.open_windows().len(), 1);
}

#[test]
fn centering_a_row_when_opening_a_popup_keeps_it_in_view() {
    let r = Rig::new(
        "ShellRoot {
            FloatingWindow { id: host; visible: true; implicitWidth: 500; implicitHeight: 500 }
            PopupWindow {
                id: menu
                anchor.window: host
                implicitWidth: 300
                implicitHeight: 200
                ListView {
                    id: rows
                    model: 40
                    spacing: 2
                    delegate: Item { width: 200; height: 24 }
                    onOriginYChanged: contentY = originY
                }
            }
            function open() {
                rows.width = 250
                rows.height = 180
                menu.visible = true
                rows.positionViewAtIndex(12, ListView.Center)
            }
            function state() {
                return [rows.indexAt(10, rows.contentY + 1), rows.indexAt(10, rows.contentY + 90)].join()
            }
        }",
    );
    dux_quick::polish::flush(r.root.engine());
    r.run("open");
    dux_quick::polish::flush(r.root.engine());
    assert_eq!(r.run("state"), "9,12");
}

#[test]
#[cfg(target_os = "linux")]
fn moving_a_panel_dismisses_its_popup_without_closing_the_panel() {
    let r = Rig::new(
        "ShellRoot {
            id: root
            property string heard: ''
            PanelWindow { id: panel; visible: false; onClosed: root.heard += 'panel ' }
            PopupWindow { id: menu; anchor.window: panel; onClosed: root.heard += 'menu ' }
            function show() { panel.screen = Quickshell.screens[0]; panel.visible = true; menu.visible = true }
            function movePanel() { panel.screen = Quickshell.screens[1] }
            function state() { return heard + panel.visible + ' ' + menu.visible }
        }",
    );
    r.screens(&[1, 2]);
    r.run("show");
    r.turn();
    assert_eq!(r.run("state"), "true true");
    r.run("movePanel");
    r.turn();
    assert_eq!(r.run("state"), "menu true false");
}

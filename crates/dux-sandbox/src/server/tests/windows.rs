//! Windows, popups, layers and the input they get.

use rune_wayland::__bindings::all::*;

use super::peer::*;
use crate::server::{Settings, limits};
use crate::window::{Input, Key, Screen, Wheel, WindowEvent, WindowOrder};

/// Events in short, with the keys of windows and surfaces left out.
pub fn short(events: &[WindowEvent]) -> Vec<String> {
    let name = |event: &WindowEvent| match event {
        WindowEvent::Toplevel { title, .. } => format!("toplevel {title}"),
        WindowEvent::Title { title, .. } => format!("title {title}"),
        WindowEvent::Mapped { mapped, .. } => format!("mapped {mapped}"),
        WindowEvent::Content { content, .. } => format!("content {}x{}", content.size.0, content.size.1),
        WindowEvent::PopupGrab { press, .. } => format!("grab {press:?}"),
        WindowEvent::Cursor { shape, .. } => format!("cursor {shape}"),
        WindowEvent::LayerChanged { layer, .. } => format!("changed {}x{}", layer.size.0, layer.size.1),
        other => format!("{other:?}").split([' ', '{']).next().unwrap().to_lowercase(),
    };
    events.iter().map(name).collect()
}

/// The window and surface of the only one among these that is new.
pub fn keys(events: &[WindowEvent]) -> (Key, Key) {
    let key = |event: &WindowEvent| match event {
        WindowEvent::Toplevel { window, surface, .. }
        | WindowEvent::Popup { window, surface, .. }
        | WindowEvent::Layer { window, surface, .. } => Some((*window, *surface)),
        _ => None,
    };
    let found: Vec<_> = events.iter().filter_map(key).collect();
    assert_eq!(found.len(), 1, "{events:?}");
    found[0]
}

fn screens() -> Settings {
    let screen = |name: &str, x| Screen {
        name: name.into(),
        position: (x, 0),
        size: (2560, 1440),
        scale: 1.5,
        refresh: 144_000,
    };
    Settings { layer_surfaces: true, screens: vec![screen("DP-1", 0), screen("DP-2", 2560)], ..settings() }
}

#[test]
fn a_window_is_told_before_it_draws_and_shown_when_it_has() {
    let (mut peer, shell) = Peer::with_shell(settings());
    let shown = peer.new_window(&shell);
    peer.send(shown.role, xdg_toplevel::REQ_SET_TITLE_OPCODE, &[S("clock")]);
    peer.send(shown.role, xdg_toplevel::REQ_SET_MIN_SIZE_OPCODE, &[I(-5), I(1 << 30)]);
    peer.sync();
    assert_eq!(short(&peer.windows()), [""; 0]);
    peer.commit(shown.surface);
    peer.commit(shown.surface);
    peer.sync();
    let events = peer.windows();
    assert_eq!(short(&events), ["toplevel clock"]);
    let WindowEvent::Toplevel { minimum, .. } = events[0] else { unreachable!() };
    assert_eq!(minimum, (0, limits::BUFFER_AXIS));

    let (window, _) = keys(&events);
    peer.order(WindowOrder::Activated { window, activated: true });
    peer.sync();
    assert!(peer.take(shown.role, xdg_toplevel::EVT_CONFIGURE_OPCODE).is_empty(), "before the shell gave it a size");
    let sized = [300, 200, 8, xdg_toplevel::State::Activated.into(), xdg_toplevel::State::Maximized.into()];
    for _ in 0..2 {
        peer.order(WindowOrder::Resize { window, size: Some((300, 200)) });
    }
    peer.sync();
    let configures = peer.take(shown.role, xdg_toplevel::EVT_CONFIGURE_OPCODE);
    assert_eq!(configures.len(), 1);
    assert_eq!([0, 1, 2, 3, 4].map(|at| configures[0].word(at)), sized);
    peer.acknowledge(shown);
    // One that says more of itself before it draws needn't begin again.
    peer.commit(shown.surface);
    peer.draw(&shell, shown.surface, 30, 20);
    assert_eq!(short(&peer.windows()), ["content 30x20", "mapped true"]);
    peer.attach(shown.surface, 0);
    peer.commit(shown.surface);
    peer.sync();
    assert_eq!(short(&peer.windows()), ["content 0x0", "mapped false"]);
    // It has to begin again, with the size it had.
    let configures = peer.take(shown.role, xdg_toplevel::EVT_CONFIGURE_OPCODE);
    assert_eq!(configures.len(), 1);
    assert_eq!([0, 1, 2, 3, 4].map(|at| configures[0].word(at)), sized);

    peer.send(shown.surface, wl_surface::REQ_DESTROY_OPCODE, &[]);
    peer.send(shown.role, xdg_toplevel::REQ_SET_TITLE_OPCODE, &[S("after")]);
    peer.send(shown.role, xdg_toplevel::REQ_DESTROY_OPCODE, &[]);
    peer.send(shown.window, xdg_surface::REQ_DESTROY_OPCODE, &[]);
    peer.sync();
    assert_eq!(short(&peer.windows()), ["gone", "surfacegone"]);
    assert_eq!(peer.over, None);

    // One that the shell won't show isn't left waiting.
    let unwanted = peer.new_window(&shell);
    peer.commit(unwanted.surface);
    peer.sync();
    let (window, _) = keys(&peer.windows());
    peer.order(WindowOrder::Close { window });
    peer.sync();
    assert_eq!(peer.take(unwanted.role, xdg_toplevel::EVT_CLOSE_OPCODE).len(), 1);
    assert_eq!(peer.take(unwanted.role, xdg_toplevel::EVT_CONFIGURE_OPCODE).len(), 1);
}

#[test]
fn a_window_with_another_application_id_is_the_workers_own() {
    for (id, floats) in [("org.plugin", true), ("", false), (crate::launch::SURFACE_APP_ID, false)] {
        let (mut peer, shell) = Peer::with_shell(settings());
        let window = peer.window(&shell, "one");
        peer.send(window.role, xdg_toplevel::REQ_SET_APP_ID_OPCODE, &[S(id)]);
        peer.draw(&shell, window.surface, 8, 8);
        let events = short(&peer.windows());
        assert_eq!(events.iter().any(|event| event == "floating"), floats, "{id}: {events:?}");
        // Later is too late.
        peer.send(window.role, xdg_toplevel::REQ_SET_APP_ID_OPCODE, &[S("org.other")]);
        peer.draw(&shell, window.surface, 9, 9);
        assert_eq!(short(&peer.windows()), ["content 9x9"]);
    }
}

#[test]
fn a_popup_is_shown_on_its_window_and_goes_when_it_is_dismissed() {
    let (mut peer, shell) = Peer::with_shell(settings());
    let owner = peer.window(&shell, "owner");
    peer.draw(&shell, owner.surface, 100, 100);
    let (parent, _) = keys(&peer.windows());
    let positioner = peer.positioner(&shell, 1 << 30, 40);
    peer.send(positioner, xdg_positioner::REQ_SET_OFFSET_OPCODE, &[I(1 << 30), I(-2)]);
    let popup = peer.popup(&shell, owner.window, positioner);
    peer.configured(popup);
    peer.draw(&shell, popup.surface, 60, 40);
    let events = peer.windows();
    assert_eq!(short(&events), ["popup", "content 60x40", "mapped true"]);
    let (window, surface) = keys(&events);
    let WindowEvent::Popup { parent: on, placement, .. } = events[0] else { unreachable!() };
    let expected = (limits::POPUP_AXIS, 40);
    assert_eq!((on, placement.size, placement.offset), (parent, expected, (limits::POPUP_OFFSET, -2)));

    peer.order(WindowOrder::Close { window });
    peer.sync();
    assert_eq!(peer.take(popup.role, xdg_popup::EVT_POPUP_DONE_OPCODE).len(), 1);
    peer.draw(&shell, popup.surface, 70, 40);
    assert_eq!(short(&peer.windows()), ["content 0x0", "gone"], "drawn after it was dismissed");
    peer.send(popup.role, xdg_popup::REQ_DESTROY_OPCODE, &[]);
    peer.send(popup.window, xdg_surface::REQ_DESTROY_OPCODE, &[]);
    peer.send(popup.surface, wl_surface::REQ_DESTROY_OPCODE, &[]);
    peer.sync();
    let events = peer.windows();
    assert_eq!(short(&events), ["surfacegone"]);
    assert!(matches!(events[0], WindowEvent::SurfaceGone { surface: gone } if gone == surface));
}

#[test]
fn a_popup_goes_with_the_contents_of_its_window() {
    let (mut peer, shell) = Peer::with_shell(settings());
    let owner = peer.window(&shell, "owner");
    peer.draw(&shell, owner.surface, 100, 100);
    let positioner = peer.positioner(&shell, 60, 40);
    let popup = peer.popup(&shell, owner.window, positioner);
    peer.configured(popup);
    peer.draw(&shell, popup.surface, 60, 40);
    peer.attach(owner.surface, 0);
    peer.commit(owner.surface);
    peer.sync();
    assert_eq!(peer.take(popup.role, xdg_popup::EVT_POPUP_DONE_OPCODE).len(), 1);

    // Another one waits until the window has contents again.
    let popup = peer.popup(&shell, owner.window, positioner);
    peer.configured(popup);
    peer.windows();
    peer.draw(&shell, popup.surface, 60, 40);
    assert_eq!(short(&peer.windows()), [""; 0]);
    peer.configured(owner);
    peer.draw(&shell, owner.surface, 100, 100);
    let both = ["content 100x100", "mapped true", "popup", "content 60x40", "mapped true"];
    assert_eq!(short(&peer.windows()), both);
}

#[test]
fn popups_that_have_no_place_are_dismissed() {
    let (mut peer, shell) = Peer::with_shell(settings());
    let owner = peer.window(&shell, "owner");
    peer.draw(&shell, owner.surface, 100, 100);
    let positioner = peer.positioner(&shell, 60, 40);
    let dismissed = |peer: &mut Peer, popup: Shown| {
        peer.commit(popup.surface);
        peer.sync();
        assert_eq!(peer.over, None);
        !peer.take(popup.role, xdg_popup::EVT_POPUP_DONE_OPCODE).is_empty()
    };
    let first = peer.popup(&shell, owner.window, positioner);
    assert!(!dismissed(&mut peer, first));
    let nested = peer.popup(&shell, first.window, positioner);
    assert!(dismissed(&mut peer, nested), "on another popup");
    let nowhere = peer.popup(&shell, 0, positioner);
    assert!(dismissed(&mut peer, nowhere), "on nothing");
    for _ in 1..limits::POPUPS {
        let popup = peer.popup(&shell, owner.window, positioner);
        assert!(!dismissed(&mut peer, popup));
    }
    let many = peer.popup(&shell, owner.window, positioner);
    assert!(dismissed(&mut peer, many), "one too many");

    let mut events = vec![];
    peer.server.as_mut().unwrap().set_windows_hidden(true, &mut events).unwrap();
    assert!(dismissed(&mut peer, first), "open when the windows were hidden");
    peer.send(many.role, xdg_popup::REQ_DESTROY_OPCODE, &[]);
    let (mut peer, shell) = Peer::with_shell(Settings { windows_hidden: true, ..settings() });
    let owner = peer.window(&shell, "owner");
    let positioner = peer.positioner(&shell, 60, 40);
    let hidden = peer.popup(&shell, owner.window, positioner);
    assert!(dismissed(&mut peer, hidden), "opened while they are");
}

#[test]
fn a_popup_takes_the_keyboard_only_for_a_press_just_now() {
    let (mut peer, shell) = Peer::with_shell(settings());
    let seat = peer.bind("wl_seat", 9);
    let pointer = peer.make(seat, wl_seat::REQ_GET_POINTER_OPCODE, &[]);
    let keyboard = peer.make(seat, wl_seat::REQ_GET_KEYBOARD_OPCODE, &[]);
    let owner = peer.window(&shell, "owner");
    peer.draw(&shell, owner.surface, 100, 100);
    let (_, surface) = keys(&peer.windows());
    let positioner = peer.positioner(&shell, 60, 40);
    peer.order(WindowOrder::Input { surface, input: Input::KeyboardEnter });
    for (key, pressed, press) in [(42, true, 75), (57, true, 76), (42, false, 0), (57, false, 0)] {
        peer.order(WindowOrder::Input { surface, input: Input::Key { key, pressed, press, pastes: None } });
    }
    peer.sync();
    let typed = peer.take(keyboard, wl_keyboard::EVT_KEY_OPCODE);
    let [shift, down, shift_up, up] = [0, 1, 2, 3].map(|at| typed[at].word(0));
    peer.order(WindowOrder::Input { surface, input: Input::PointerEnter(1.0, 1.0) });
    let press = |peer: &mut Peer, pressed| {
        peer.order(WindowOrder::Input { surface, input: Input::Button { button: 0x110, pressed, press: 77 } });
        peer.sync();
        peer.take(pointer, wl_pointer::EVT_BUTTON_OPCODE).pop().unwrap().word(0)
    };
    let (pressed, released) = (press(&mut peer, true), press(&mut peer, false));
    let serials = [
        (pressed, Some(77)),
        (shift, Some(75)),
        (down, Some(76)),
        // As of a menu that opens when the key is let go, or Shift before it.
        (shift_up, Some(76)),
        (up, Some(76)),
        (released, None),
        (pressed + 1000, None),
    ];
    for (serial, press) in serials {
        peer.windows();
        let popup = peer.popup(&shell, owner.window, positioner);
        peer.send(popup.role, xdg_popup::REQ_GRAB_OPCODE, &[U(seat), U(serial)]);
        peer.configured(popup);
        peer.sync();
        assert_eq!(peer.take(popup.role, xdg_popup::EVT_POPUP_DONE_OPCODE).is_empty(), press.is_some(), "{serial}");
        let Some(press) = press else { continue };
        peer.draw(&shell, popup.surface, 8, 8);
        assert_eq!(short(&peer.windows()), ["popup", "content 8x8", &format!("grab Some({press})"), "mapped true"]);
        peer.attach(popup.surface, 0);
        peer.configured(popup);
        peer.draw(&shell, popup.surface, 8, 8);
        let again = ["content 0x0", "grab None", "mapped false", "content 8x8", "mapped true"];
        assert_eq!(short(&peer.windows()), again, "shown again it doesn't answer a press");
    }
}

#[test]
fn a_layer_is_shown_with_the_size_the_shell_gives_it() {
    let (mut peer, shell) = Peer::with_shell(screens());
    let layers = peer.bind("zwlr_layer_shell_v1", 4);
    let output = peer.bind("wl_output", 4);
    peer.sync();
    assert_eq!(peer.take(output, wl_output::EVT_NAME_OPCODE)[0].text(0), "DP-1");
    let surface = peer.surface(&shell);
    let create = zwlr_layer_shell_v1::REQ_GET_LAYER_SURFACE_OPCODE;
    let layer = peer.make(layers, create, &[U(surface), U(output), U(2), S("../evil name")]);
    peer.send(layer, zwlr_layer_surface_v1::REQ_SET_ANCHOR_OPCODE, &[U(13)]);
    peer.send(layer, zwlr_layer_surface_v1::REQ_SET_SIZE_OPCODE, &[U(0), U(u32::MAX)]);
    peer.commit(surface);
    peer.sync();
    let events = peer.windows();
    let (window, _) = keys(&events);
    let WindowEvent::Layer { layer: state, .. } = &events[0] else { panic!("{events:?}") };
    assert_eq!(state.screen.as_deref(), Some("DP-1"));
    assert_eq!((state.namespace.as_str(), state.size), ("plugin", (0, limits::BUFFER_AXIS)));

    let popup = {
        let positioner = peer.positioner(&shell, 60, 40);
        let popup = peer.popup(&shell, 0, positioner);
        peer.send(layer, zwlr_layer_surface_v1::REQ_GET_POPUP_OPCODE, &[U(popup.role)]);
        peer.configured(popup);
        popup
    };
    let configured = |peer: &mut Peer, window| {
        for _ in 0..2 {
            peer.order(WindowOrder::LayerSize { window, size: (2560, 30) });
        }
        peer.sync();
        let configures = peer.take(layer, zwlr_layer_surface_v1::EVT_CONFIGURE_OPCODE);
        assert_eq!(configures.len(), 1);
        assert_eq!((configures[0].word(1), configures[0].word(2)), (2560, 30));
        peer.send(layer, zwlr_layer_surface_v1::REQ_ACK_CONFIGURE_OPCODE, &[U(configures[0].word(0))]);
    };
    configured(&mut peer, window);
    peer.draw(&shell, surface, 2560, 30);
    assert_eq!(short(&peer.windows()), ["content 2560x30", "mapped true"]);
    assert_eq!(peer.take(surface, wl_surface::EVT_ENTER_OPCODE)[0].word(0), output);
    peer.draw(&shell, popup.surface, 60, 40);
    assert_eq!(short(&peer.windows()), ["popup", "content 60x40", "mapped true"]);

    // Taken away and shown again it is a new one.
    peer.attach(surface, 0);
    peer.commit(surface);
    peer.sync();
    assert_eq!(short(&peer.windows()), ["content 0x0", "gone", "content 0x0", "gone"]);
    peer.commit(surface);
    peer.sync();
    let (again, key) = keys(&peer.windows());
    assert_ne!(again, window);
    configured(&mut peer, again);

    // Its screen changes, and goes.
    let Settings { mut screens, .. } = screens();
    screens[0].size = (1920, 1080);
    peer.take(output, wl_output::EVT_MODE_OPCODE);
    peer.server.as_mut().unwrap().set_screens(screens.clone()).unwrap();
    peer.sync();
    assert_eq!(peer.take(output, wl_output::EVT_MODE_OPCODE).len(), 1);
    assert!(peer.take(output, wl_output::EVT_NAME_OPCODE).is_empty(), "named a second time");
    peer.server.as_mut().unwrap().set_screens(vec![screens.pop().unwrap()]).unwrap();
    peer.sync();
    assert_eq!(peer.take(layer, zwlr_layer_surface_v1::EVT_CLOSED_OPCODE).len(), 1);
    assert_eq!(short(&peer.windows()), ["gone"]);
    let removed = peer.take(peer.registry, wl_registry::EVT_GLOBAL_REMOVE_OPCODE);
    assert_eq!(removed.len(), 1);
    peer.heard.retain(|heard| heard.object != peer.registry || heard.word(0) != removed[0].word(0));
    peer.draw(&shell, surface, 2560, 30);
    assert_eq!(short(&peer.windows()), [""; 0], "drawn after it was closed");
    peer.take(surface, wl_surface::EVT_ENTER_OPCODE);
    let other = peer.bind("wl_output", 4);
    peer.order(WindowOrder::Entered { surface: key, screen: Some("DP-2".into()) });
    peer.sync();
    assert_eq!(peer.take(other, wl_output::EVT_NAME_OPCODE)[0].text(0), "DP-2");
    assert!(peer.take(surface, wl_surface::EVT_ENTER_OPCODE).is_empty(), "it is on no screen");

    for count in 0..=limits::LAYER_SURFACES {
        let surface = peer.surface(&shell);
        let layer = peer.make(layers, create, &[U(surface), U(0), U(2), S("bar")]);
        peer.sync();
        let closed = !peer.take(layer, zwlr_layer_surface_v1::EVT_CLOSED_OPCODE).is_empty();
        // The one from before still counts.
        assert_eq!(closed, count + 1 >= limits::LAYER_SURFACES, "{count}");
    }
}

#[test]
fn a_worker_that_may_not_have_layers_sees_neither_them_nor_the_screens() {
    let mut peer = Peer::new(Settings { layer_surfaces: false, ..screens() });
    assert!(!peer.heard.iter().any(|heard| heard.object == peer.registry && heard.text(1).contains("layer")));
    let output = peer.bind("wl_output", 4);
    peer.sync();
    assert_eq!(peer.take(output, wl_output::EVT_NAME_OPCODE)[0].text(0), "sandbox");
    peer.send(peer.registry, wl_registry::REQ_BIND_OPCODE, &[U(10), S("zwlr_layer_shell_v1"), U(4), U(peer.next)]);
    peer.assert_over("not something that is offered");
}

#[test]
fn what_breaks_the_protocol_of_windows_ends_the_worker() {
    let layered = |peer: &mut Peer, shell: &Shell, layer| {
        let layers = peer.bind("zwlr_layer_shell_v1", 4);
        let surface = peer.surface(shell);
        let args = [U(surface), U(0), U(layer), S("bar")];
        (surface, peer.make(layers, zwlr_layer_shell_v1::REQ_GET_LAYER_SURFACE_OPCODE, &args))
    };
    let attack: [(&str, &dyn Fn(&mut Peer, &Shell)); 11] = [
        ("first configure", &|peer, shell| {
            let window = peer.new_window(shell);
            peer.draw_unchecked(shell, window.surface);
        }),
        ("role object must be destroyed first", &|peer, shell| {
            let window = peer.new_window(shell);
            peer.send(window.window, xdg_surface::REQ_DESTROY_OPCODE, &[]);
        }),
        ("no size", &|peer, shell| {
            let owner = peer.new_window(shell);
            let positioner = peer.make(shell.wm, xdg_wm_base::REQ_CREATE_POSITIONER_OPCODE, &[]);
            peer.popup(shell, owner.window, positioner);
        }),
        ("another kind", &|peer, shell| {
            let owner = peer.new_window(shell);
            peer.popup(shell, owner.window, owner.surface);
        }),
        ("already has a role", &|peer, shell| {
            let window = peer.new_window(shell);
            peer.make(shell.wm, xdg_wm_base::REQ_GET_XDG_SURFACE_OPCODE, &[U(window.surface)]);
        }),
        ("already has a role", &|peer, shell| {
            let window = peer.new_window(shell);
            peer.make(window.window, xdg_surface::REQ_GET_TOPLEVEL_OPCODE, &[]);
        }),
        ("first configure", &|peer, shell| {
            let (surface, layer) = layered(peer, shell, 2);
            peer.send(layer, zwlr_layer_surface_v1::REQ_SET_SIZE_OPCODE, &[U(9), U(9)]);
            peer.draw_unchecked(shell, surface);
        }),
        ("both anchors", &|peer, shell| {
            let (surface, layer) = layered(peer, shell, 2);
            peer.send(layer, zwlr_layer_surface_v1::REQ_SET_ANCHOR_OPCODE, &[U(1)]);
            peer.commit(surface);
        }),
        ("not an anchor", &|peer, shell| {
            let (_, layer) = layered(peer, shell, 2);
            peer.send(layer, zwlr_layer_surface_v1::REQ_SET_ANCHOR_OPCODE, &[U(64)]);
        }),
        ("not a layer", &|peer, shell| _ = layered(peer, shell, 9)),
        ("not a keyboard interactivity", &|peer, shell| {
            let (_, layer) = layered(peer, shell, 2);
            peer.send(layer, zwlr_layer_surface_v1::REQ_SET_KEYBOARD_INTERACTIVITY_OPCODE, &[U(7)]);
        }),
    ];
    for (why, attack) in attack {
        let (mut peer, shell) = Peer::with_shell(screens());
        attack(&mut peer, &shell);
        peer.assert_over(why);
    }
}

#[test]
fn input_goes_to_the_surface_that_has_it_and_to_none_that_is_gone() {
    let (mut peer, shell) = Peer::with_shell(settings());
    let seat = peer.bind("wl_seat", 9);
    let pointer = peer.make(seat, wl_seat::REQ_GET_POINTER_OPCODE, &[]);
    let keyboard = peer.make(seat, wl_seat::REQ_GET_KEYBOARD_OPCODE, &[]);
    let window = peer.window(&shell, "one");
    peer.draw(&shell, window.surface, 8, 8);
    let (_, surface) = keys(&peer.windows());
    // The keymap and how keys repeat.
    peer.heard.clear();
    let key = |key, pressed| Input::Key { key, pressed, press: 1, pastes: None };
    let inputs = [
        Input::PointerMove(1.0, 1.0),
        key(30, true),
        Input::PointerEnter(1.5, 2.0),
        Input::KeyboardEnter,
        key(31, false),
        key(30, true),
        key(30, true),
        Input::PointerLeave,
        Input::Button { button: 0x110, pressed: true, press: 1 },
    ];
    for input in inputs {
        peer.order(WindowOrder::Input { surface, input });
    }
    peer.sync();
    let heard: Vec<_> = peer.heard.iter().filter(|heard| [pointer, keyboard].contains(&heard.object)).collect();
    let (enter, leave, frame) = (0, 1, wl_pointer::EVT_FRAME_OPCODE);
    let expected = [
        (pointer, enter),
        (pointer, frame),
        (keyboard, wl_keyboard::EVT_ENTER_OPCODE),
        (keyboard, wl_keyboard::EVT_MODIFIERS_OPCODE),
        (keyboard, wl_keyboard::EVT_KEY_OPCODE),
        (pointer, leave),
        (pointer, frame),
    ];
    assert_eq!(heard.iter().map(|heard| (heard.object, heard.opcode)).collect::<Vec<_>>(), expected);
    assert_eq!((heard[0].word(1), heard[0].word(2), heard[0].word(3)), (window.surface, 384, 512));
    peer.heard.clear();

    // Gone with the keyboard and a key held.
    peer.send(window.surface, wl_surface::REQ_DESTROY_OPCODE, &[]);
    peer.sync();
    // Without it the key would repeat for ever.
    assert_eq!(peer.take(keyboard, wl_keyboard::EVT_LEAVE_OPCODE)[0].word(1), window.surface);
    for input in [key(30, false), Input::KeyboardLeave, Input::PointerEnter(1.0, 1.0)] {
        peer.order(WindowOrder::Input { surface, input });
    }
    peer.sync();
    assert!(!peer.heard.iter().any(|heard| [pointer, keyboard].contains(&heard.object)));
}

#[test]
fn a_worker_has_a_keyboard_before_the_users_is_known() {
    let (mut peer, _) = Peer::with_shell(settings());
    let seat = peer.bind("wl_seat", 9);
    let keyboard = peer.make(seat, wl_seat::REQ_GET_KEYBOARD_OPCODE, &[]);
    peer.sync();
    let told = |peer: &mut Peer| {
        let repeat = peer.take(keyboard, wl_keyboard::EVT_REPEAT_INFO_OPCODE).pop().unwrap();
        let size = peer.take(keyboard, wl_keyboard::EVT_KEYMAP_OPCODE).pop().unwrap().word(1) as usize;
        let mut text = vec![1; size + 1];
        let length = rustix::io::pread(peer.files.pop().unwrap(), &mut text, 0).unwrap();
        assert_eq!((length, text[size - 1]), (size, 0));
        text.truncate(size - 1);
        (String::from_utf8(text).unwrap(), [repeat.word(0), repeat.word(1)])
    };
    let (text, repeat) = told(&mut peer);
    assert!(text.starts_with("xkb_keymap {"), "{text}");
    assert_eq!(repeat, [25, 400]);
    let keymap = Some(b"the user's".as_slice().into());
    let users = crate::window::Keyboard { keymap, held: Default::default(), repeat: (30, 200) };
    peer.server.as_mut().unwrap().set_keyboard(Some(users)).unwrap();
    peer.sync();
    assert_eq!(told(&mut peer), ("the user's".into(), [30, 200]));
}

#[test]
fn a_window_is_on_the_screen_that_was_just_plugged_in() {
    let Settings { screens: all, .. } = screens();
    for told_first in [false, true] {
        let (mut peer, shell) = Peer::with_shell(Settings { screens: vec![all[0].clone()], ..screens() });
        let old = peer.bind("wl_output", 4);
        let window = peer.window(&shell, "one");
        peer.draw(&shell, window.surface, 8, 8);
        let (_, surface) = keys(&peer.windows());
        assert_eq!(peer.take(window.surface, wl_surface::EVT_ENTER_OPCODE)[0].word(0), old);
        peer.take(peer.registry, wl_registry::EVT_GLOBAL_OPCODE);

        let entered = || WindowOrder::Entered { surface, screen: Some("DP-2".into()) };
        if told_first {
            peer.order(entered());
        }
        peer.server.as_mut().unwrap().set_screens(all.clone()).unwrap();
        if !told_first {
            peer.order(entered());
        }
        peer.sync();
        assert_eq!(peer.take(window.surface, wl_surface::EVT_LEAVE_OPCODE)[0].word(0), old);
        let new = peer.bind("wl_output", 4);
        peer.sync();
        let entered = peer.take(window.surface, wl_surface::EVT_ENTER_OPCODE);
        assert_eq!(entered.iter().map(|heard| heard.word(0)).collect::<Vec<_>>(), [new], "{told_first}");

        // Without any it waits for the next.
        peer.server.as_mut().unwrap().set_screens(Vec::new()).unwrap();
        peer.sync();
        assert_eq!(peer.take(window.surface, wl_surface::EVT_LEAVE_OPCODE)[0].word(0), new);
        peer.take(peer.registry, wl_registry::EVT_GLOBAL_OPCODE);
        peer.server.as_mut().unwrap().set_screens(vec![all[0].clone()]).unwrap();
        peer.sync();
        let next = peer.bind("wl_output", 4);
        peer.sync();
        assert_eq!(peer.take(window.surface, wl_surface::EVT_ENTER_OPCODE)[0].word(0), next);

        // Hidden it is on none.
        peer.attach(window.surface, 0);
        peer.commit(window.surface);
        peer.sync();
        assert_eq!(peer.take(window.surface, wl_surface::EVT_LEAVE_OPCODE)[0].word(0), next);
        peer.take(peer.registry, wl_registry::EVT_GLOBAL_OPCODE);
        peer.order(WindowOrder::Entered { surface, screen: Some("DP-2".into()) });
        peer.server.as_mut().unwrap().set_screens(all.clone()).unwrap();
        peer.sync();
        let other = peer.bind("wl_output", 4);
        peer.sync();
        assert_eq!(peer.take(other, wl_output::EVT_NAME_OPCODE)[0].text(0), "DP-2");
        assert!(peer.take(window.surface, wl_surface::EVT_ENTER_OPCODE).is_empty());
    }
}

#[test]
fn a_layer_that_names_no_screen_is_where_the_shell_says() {
    let Settings { screens: all, .. } = screens();
    for told_first in [false, true] {
        let (mut peer, shell) = Peer::with_shell(Settings { screens: vec![all[0].clone()], ..screens() });
        let layers = peer.bind("zwlr_layer_shell_v1", 4);
        let first = peer.bind("wl_output", 4);
        peer.take(peer.registry, wl_registry::EVT_GLOBAL_OPCODE);
        peer.server.as_mut().unwrap().set_screens(all.clone()).unwrap();
        peer.sync();
        let second = peer.bind("wl_output", 4);
        let surface = peer.surface(&shell);
        let create = zwlr_layer_shell_v1::REQ_GET_LAYER_SURFACE_OPCODE;
        let layer = peer.make(layers, create, &[U(surface), U(0), U(2), S("bar")]);
        peer.send(layer, zwlr_layer_surface_v1::REQ_SET_SIZE_OPCODE, &[U(8), U(8)]);
        peer.commit(surface);
        peer.sync();
        let (window, key) = keys(&peer.windows());
        peer.order(WindowOrder::LayerSize { window, size: (8, 8) });
        peer.sync();
        let serial = peer.take(layer, zwlr_layer_surface_v1::EVT_CONFIGURE_OPCODE)[0].word(0);
        peer.send(layer, zwlr_layer_surface_v1::REQ_ACK_CONFIGURE_OPCODE, &[U(serial)]);

        let entered = || WindowOrder::Entered { surface: key, screen: Some("DP-2".into()) };
        if told_first {
            peer.order(entered());
        }
        peer.draw(&shell, surface, 8, 8);
        if !told_first {
            peer.order(entered());
        }
        peer.sync();
        let [on, off] = [wl_surface::EVT_ENTER_OPCODE, wl_surface::EVT_LEAVE_OPCODE]
            .map(|opcode| peer.take(surface, opcode).iter().map(|heard| heard.word(0)).collect::<Vec<_>>());
        // It is on the first until the shell knows better.
        let expected = if told_first { (vec![second], vec![]) } else { (vec![first, second], vec![first]) };
        assert_eq!((on, off), expected, "{told_first}");
    }
}

#[test]
fn slow_fingers_do_not_scroll_as_a_wheel_does() {
    let (mut peer, shell) = Peer::with_shell(settings());
    let seat = peer.bind("wl_seat", 9);
    let pointer = peer.make(seat, wl_seat::REQ_GET_POINTER_OPCODE, &[]);
    let window = peer.window(&shell, "one");
    peer.draw(&shell, window.surface, 8, 8);
    let (_, surface) = keys(&peer.windows());
    peer.order(WindowOrder::Input { surface, input: Input::PointerEnter(1.0, 1.0) });
    let mut scrolled = |pixels, angle| {
        let wheel = Wheel { angle: (0.0, angle), pixels, ended: false };
        peer.order(WindowOrder::Input { surface, input: Input::Wheel(wheel) });
        peer.sync();
        let [source, far, turned] =
            [wl_pointer::EVT_AXIS_SOURCE_OPCODE, wl_pointer::EVT_AXIS_OPCODE, wl_pointer::EVT_AXIS_VALUE120_OPCODE]
                .map(|opcode| peer.take(pointer, opcode));
        (source[0].word(0), far.len(), turned.len())
    };
    let [fingers, wheel] = [wl_pointer::AxisSource::Finger, wl_pointer::AxisSource::Wheel].map(u32::from);
    assert_eq!(scrolled(Some((0.0, 0.0)), -4.0), (fingers, 0, 0));
    assert_eq!(scrolled(Some((0.0, -1.0)), -4.0), (fingers, 1, 0));
    assert_eq!(scrolled(None, -120.0), (wheel, 1, 1));
}

#[test]
fn the_pointer_has_the_shape_the_worker_asks_for_where_it_has_the_pointer() {
    let (mut peer, shell) = Peer::with_shell(settings());
    let (seat, cursors) = (peer.bind("wl_seat", 9), peer.bind("wp_cursor_shape_manager_v1", 1));
    let pointer = peer.make(seat, wl_seat::REQ_GET_POINTER_OPCODE, &[]);
    let cursor = peer.make(cursors, wp_cursor_shape_manager_v1::REQ_GET_POINTER_OPCODE, &[U(pointer)]);
    let window = peer.window(&shell, "one");
    peer.draw(&shell, window.surface, 8, 8);
    let (_, surface) = keys(&peer.windows());
    peer.order(WindowOrder::Input { surface, input: Input::PointerEnter(1.0, 1.0) });
    peer.sync();
    let serial = peer.take(pointer, wl_pointer::EVT_ENTER_OPCODE)[0].word(0);
    let set = wp_cursor_shape_device_v1::REQ_SET_SHAPE_OPCODE;
    for (serial, shape) in [(serial - 1, 3), (serial, 4), (serial, 4)] {
        peer.send(cursor, set, &[U(serial), U(shape)]);
    }
    peer.send(pointer, wl_pointer::REQ_SET_CURSOR_OPCODE, &[U(serial), U(0), I(0), I(0)]);
    peer.sync();
    assert_eq!(short(&peer.windows()), ["cursor 4", "cursor 0"]);
    peer.order(WindowOrder::Input { surface, input: Input::PointerLeave });
    peer.order(WindowOrder::Input { surface, input: Input::PointerEnter(1.0, 1.0) });
    assert_eq!(short(&peer.windows()), ["cursor 1"]);
    peer.send(cursor, set, &[U(serial), U(99)]);
    peer.assert_over("not a shape");
}

#[test]
fn a_popup_is_placed_by_its_anchor_and_gravity() {
    let (mut peer, shell) = Peer::with_shell(settings());
    let owner = peer.window(&shell, "owner");
    for (anchor, gravity, x, y) in [(0, 0, -5, 5), (8, 8, 40, 30), (1, 1, -5, -20), (6, 7, 10, -10)] {
        let positioner = peer.positioner(&shell, 60, 40);
        peer.send(positioner, xdg_positioner::REQ_SET_ANCHOR_OPCODE, &[U(anchor)]);
        peer.send(positioner, xdg_positioner::REQ_SET_GRAVITY_OPCODE, &[U(gravity)]);
        let popup = peer.popup(&shell, owner.window, positioner);
        peer.commit(popup.surface);
        peer.sync();
        let configure = &peer.take(popup.role, xdg_popup::EVT_CONFIGURE_OPCODE)[0];
        assert_eq!((configure.word(0) as i32, configure.word(1) as i32), (x, y), "{anchor} {gravity}");
    }
}

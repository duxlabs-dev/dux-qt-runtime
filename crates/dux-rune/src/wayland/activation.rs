//! Asking for a window to come forward, ours or another application's.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use rune_wayland::protocol::wl_surface::WlSurface;
use rune_wayland::xdg::activation::v1::client::{
    xdg_activation_token_v1::{self, XdgActivationTokenV1},
    xdg_activation_v1::XdgActivationV1,
};
use rune_wayland::{Connection, Dispatch, QueueHandle, delegate_noop};

use super::link::{Link, State};
use super::window::Of;
use super::{Later, RunePlatform};

type Done = Box<dyn FnOnce(Option<String>)>;

/// How long a window may take to open after the click that opens it.
const GIVEN_FOR: Duration = Duration::from_secs(5);

/// What a token is for.
pub(crate) enum Asked {
    Window(Of),
    Other(u64),
}

#[derive(Default)]
pub(crate) struct Tokens {
    asked: RefCell<BTreeMap<u64, Done>>,
    next: Cell<u64>,
    /// From the tray, with the click that comes next.
    given: RefCell<Option<(String, Instant)>>,
}

impl Tokens {
    pub fn give(&self, token: String) {
        *self.given.borrow_mut() = Some((token, Instant::now()));
    }

    fn take_given(&self) -> Option<String> {
        self.given.take().filter(|(_, at)| at.elapsed() < GIVEN_FOR).map(|(token, _)| token)
    }
}

/// A token for a window that opens: what started the program may have left one for its first. The variable stays, but
/// counts once.
pub(crate) fn opened(platform: &RunePlatform, link: &Link, surface: &WlSurface) {
    static LAUNCHER: OnceLock<()> = OnceLock::new();
    let first = || LAUNCHER.set(()).ok().and_then(|()| std::env::var("XDG_ACTIVATION_TOKEN").ok());
    if let Some(a) = &link.activation
        && let Some(token) = first().or_else(|| platform.tokens.take_given())
    {
        a.activate(token, surface);
    }
}

/// The compositor decides by the input that led here.
pub(crate) fn ask(platform: &RunePlatform, link: &Link, of: Of) {
    let Some(a) = &link.activation else { return platform.missing("activating a window without xdg-activation") };
    if let Some(surface) = platform.alive(&of).and_then(|w| w.surface())
        && let Some(token) = platform.tokens.take_given()
    {
        return a.activate(token, &surface);
    }
    request(platform, link, a, Asked::Window(of));
}

/// A token for another application, or none if the compositor has no such thing.
pub(crate) fn token(platform: &RunePlatform, done: Done) {
    let link = platform.link();
    let Some((link, a)) = link.as_ref().and_then(|l| Some((l, l.activation.as_ref()?))) else { return done(None) };
    let tokens = &platform.tokens;
    let id = tokens.next.get();
    tokens.next.set(id + 1);
    tokens.asked.borrow_mut().insert(id, done);
    request(platform, link, a, Asked::Other(id));
}

fn request(platform: &RunePlatform, link: &Link, a: &XdgActivationV1, asked: Asked) {
    let window = matches!(asked, Asked::Window(_));
    let token = a.get_activation_token(&link.qh, asked);
    if let Some(seat) = platform.seat() {
        let serial = if window { seat.activation_serial.get() } else { seat.serial.get() };
        if let Some(serial) = serial {
            token.set_serial(serial, &seat.wl);
        }
        let from = seat.keyboard.focus.get().and_then(|of| platform.alive(&of)).and_then(|w| w.surface());
        if let Some(from) = from {
            token.set_surface(&from);
        }
    }
    token.set_app_id(platform.app_id.borrow().clone());
    token.commit();
}

impl Dispatch<XdgActivationTokenV1, Asked> for State {
    fn event(
        state: &mut Self,
        wl: &XdgActivationTokenV1,
        event: xdg_activation_token_v1::Event,
        asked: &Asked,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let xdg_activation_token_v1::Event::Done { token } = event else { return };
        wl.destroy();
        let platform = &state.platform;
        let of = match asked {
            Asked::Window(of) => of,
            Asked::Other(id) => {
                let done = platform.tokens.asked.borrow_mut().remove(id);
                if let Some(done) = done {
                    platform.later(Later::Call(Box::new(move || done(Some(token)))));
                }
                return;
            }
        };
        let surface = platform.alive(of).and_then(|w| w.surface());
        if let (Some(link), Some(surface)) = (platform.link(), surface)
            && let Some(a) = &link.activation
        {
            a.activate(token, &surface);
        }
    }
}

delegate_noop!(State: ignore XdgActivationV1);

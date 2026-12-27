use std::sync::Arc;
use std::time::Instant;

use dux_scene::Size;
use rune::runtime::{AppDriver, RuntimeCore};
use rune::{Env, Runtime};
use rune_host::app::{App, Args, run::AppInit};
use rune_host::frame::after_presented::{InlineU64s, PresentedOutcome};
use rune_host::overlay::OverlayHost;
use rune_host::overlay::headless::{HeadlessDesktop, HeadlessDisplay, HeadlessOverlay, overlay_defaults_from_app};

use super::{install_hooks, rune};

pub type Waker = Arc<dyn Fn() + Send + Sync>;

/// The overlays that a Rune app opens, for a parent that shows them in its own windows.
pub struct Guests {
    arrive: Box<dyn FnMut() -> Vec<OverlayHost>>,
    wake: Waker,
}

impl Guests {
    pub fn of<S: 'static>(app: App<S>, wake: Waker) -> Self {
        install_hooks();
        let defaults = overlay_defaults_from_app(&app);
        let App { spec, init, shared, .. } = app;
        let state = match init {
            AppInit::Spec => (spec.init)(),
            AppInit::Sync(make) => make(),
            AppInit::Prewarm(make) => make.finish(),
        };
        let mut root = Runtime::with_text_hosted(state, spec.view, (1., 1.), Env::new(false, 1.), Default::default());
        root.poll = spec.poll;
        if let Some(setup) = spec.setup {
            setup(&mut root.state, wake.clone());
        }
        shared.core.connect(wake.clone());
        let arrive = move || {
            shared.drain(|update| _ = root.update_if(update));
            root.with_scoped_driver(|core, app| core.poll_hidden_or_arm_follow_up(app));
            let made = shared.core.take_overlays().into_iter().filter_map(|build| build(&defaults));
            made.map(|pending| pending.into_overlay_host()).collect()
        };
        Self { arrive: Box::new(arrive), wake }
    }

    /// Those opened since, by name.
    pub fn arrived(&mut self) -> Vec<(&'static str, Guest)> {
        let hosts = (self.arrive)();
        hosts.into_iter().map(|host| (host.name(), Guest::new(host, self.wake.clone()))).collect()
    }
}

struct Display(Size);

impl HeadlessDesktop for Display {
    fn display_count(&self) -> usize {
        1
    }
    fn display_at(&self, _: usize) -> HeadlessDisplay {
        HeadlessDisplay { id: 1, frame: [0., 0., self.0.w, self.0.h], primary: true }
    }
    fn primary_display_id(&self) -> u32 {
        1
    }
    fn pointer(&self) -> Option<(f64, f64)> {
        None
    }
}

/// What the app wants of the window around its overlay.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Showing {
    pub is_shown: bool,
    pub wants_keys: bool,
    pub is_closed: bool,
    pub size: Size,
}

pub struct Guest {
    overlay: Box<HeadlessOverlay>,
    since: Instant,
    display: Display,
    wants_keys: bool,
    unshown: InlineU64s,
}

impl Guest {
    fn new(host: OverlayHost, wake: Waker) -> Self {
        let overlay = HeadlessOverlay::prepare(host, &Args::default(), false, false, None, 1., false, wake)
            .expect("only a scene can fail");
        Self {
            overlay: Box::new(overlay),
            since: Instant::now(),
            display: Display(Size::new(1., 1.)),
            wants_keys: false,
            unshown: InlineU64s::new(),
        }
    }

    pub fn core(&self) -> &RuntimeCore {
        self.overlay.rt()
    }

    pub fn core_mut(&mut self) -> &mut RuntimeCore {
        self.overlay.rt_mut()
    }

    pub fn drive<T>(&mut self, f: impl FnOnce(&mut RuntimeCore, &mut dyn AppDriver) -> T) -> T {
        let (mut f, mut out) = (Some(f), None);
        self.overlay.with_driver(&mut |core, app| out = f.take().map(|f| f(core, app)));
        out.expect("the driver runs once")
    }

    /// The display that the app's sizes and placements are for.
    pub fn set_display(&mut self, size: Size) {
        if self.display.0 == size {
            return;
        }
        self.display = Display(size);
        let scale = self.core().window_scale();
        self.overlay.resolve_frame(&self.display, scale);
    }

    pub fn has_news(&self) -> bool {
        self.overlay.pending()
    }

    pub fn opacity(&self) -> f32 {
        self.overlay.opacity()
    }

    pub(super) fn update(&mut self, change: impl FnOnce(&mut rune::Tx)) {
        self.drive(|core, app| {
            let (mut tx, stall) = core.begin_update(app);
            change(&mut tx);
            core.finish_update(app, stall, tx, true, false);
        });
    }

    pub(super) fn catch_up(&mut self, now: Instant) -> Showing {
        let changes = self.overlay.drain(&self.display, now.saturating_duration_since(self.since).as_secs_f64());
        if !self.overlay.drawing() {
            self.tell_presented(PresentedOutcome::Discarded);
        }
        self.wants_keys = self.overlay.can_key() && (changes.keys || self.wants_keys && !changes.release_keys);
        if !self.overlay.drawing() && !self.overlay.finished() {
            self.drive(|core, app| core.poll_hidden_or_arm_follow_up(app));
        }
        self.showing()
    }

    pub fn showing(&self) -> Showing {
        let (w, h) = self.overlay.size();
        Showing {
            is_shown: self.overlay.drawing(),
            wants_keys: self.wants_keys,
            is_closed: self.overlay.finished(),
            size: Size::new(w.into(), h.into()),
        }
    }

    pub(super) fn frame(&mut self, now: Instant, gap: f64, room: (f32, f32), scale: f32) -> (bool, Size) {
        self.overlay.tick_presence(now.saturating_duration_since(self.since).as_secs_f64());
        let showing = self.catch_up(now);
        if !showing.is_shown {
            return (false, showing.size);
        }
        if gap > 0. {
            self.tell_presented(PresentedOutcome::Presented(None));
        }
        self.core_mut().set_viewport(room, scale);
        let is_moving = self.drive(|core, app| {
            let is_outer = core.begin_outer_frame_scope();
            let is_moving = core.frame_after_gap(app, gap);
            if is_outer {
                core.end_outer_frame_scope();
            }
            is_moving
        });
        self.core_mut().take_after_presented_inline().for_each(|id| self.unshown.push_back(id));
        self.overlay.deliver_committed_headless();
        let has_more = self.overlay.fading() || self.has_news() || self.core().stale() || !self.unshown.is_empty();
        (is_moving || has_more, showing.size)
    }

    fn tell_presented(&mut self, outcome: PresentedOutcome) {
        if self.unshown.is_empty() {
            return;
        }
        let pending = std::mem::take(&mut self.unshown);
        self.drive(|core, app| {
            pending.for_each(|id| {
                core.deliver_after_presented(app, id, outcome);
            });
        });
    }
}

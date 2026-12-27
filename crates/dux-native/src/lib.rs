#![cfg(feature = "views")]

#[cfg(feature = "surfaces")]
mod guest;
mod paint;
mod regions;
mod sheet;
mod theme;
#[cfg(feature = "surfaces")]
pub use guest::{Guest, Guests, Showing};
pub use sheet::{Ask, Print, Sheet};
use std::rc::Rc;
use std::time::{Duration, Instant};
pub use theme::{Theme, WrappedText, text_style, wrapped_text};

use dux_rune::text::RuneText;
use dux_scene::{Affine, Cmd, DisplayList, Rect, Size};
use rune::runtime::{AppDriver, RuntimeCore};
use rune::{Cx, El, Env, Runtime};
use rune_runtime::runtime::input::help::machine::Tip;
use rune_runtime_paint::runtime::paint::caches::PaintSlotExt;

pub mod rune {
    pub use rune_a11y;
    #[cfg(feature = "surfaces")]
    pub use rune_host::app::{App, AppHandle, AppSpec};
    #[cfg(feature = "surfaces")]
    pub use rune_host::overlay::{
        OverlayHandle, OverlaySpec,
        options::{KeyPolicy, OverlayOptions},
    };
    pub use rune_runtime::*;
}

enum Body<S: 'static> {
    Own(Box<Runtime<S>>),
    #[cfg(feature = "surfaces")]
    Guest(Guest, S),
}

impl<S: 'static> Body<S> {
    fn core(&self) -> &RuntimeCore {
        match self {
            Self::Own(rt) => rt.core(),
            #[cfg(feature = "surfaces")]
            Self::Guest(guest, _) => guest.core(),
        }
    }

    fn core_mut(&mut self) -> &mut RuntimeCore {
        match self {
            Self::Own(rt) => rt.core_mut(),
            #[cfg(feature = "surfaces")]
            Self::Guest(guest, _) => guest.core_mut(),
        }
    }

    fn drive<T>(&mut self, f: impl FnOnce(&mut RuntimeCore, &mut dyn AppDriver) -> T) -> T {
        match self {
            Self::Own(rt) => rt.with_scoped_driver(|core, app| f(core, app)),
            #[cfg(feature = "surfaces")]
            Self::Guest(guest, _) => guest.drive(f),
        }
    }

    fn keeps_text(&self) -> bool {
        match self {
            Self::Own(_) => false,
            #[cfg(feature = "surfaces")]
            Self::Guest(..) => true,
        }
    }
}

pub struct Tree<S: 'static> {
    body: Body<S>,
    resources: Rc<RuneText>,
    residency: Rc<dux_rune::text::Residency>,
    last: Option<Instant>,
    slots: u32,
    regions: regions::Regions,
    rows: regions::Rows,
    hands_help: bool,
    scale: f64,
    motion: bool,
}

pub struct Frame {
    pub paint: Cmd,
    pub insertions: Vec<Insertion>,
    pub motion: bool,
    pub wake: Option<Duration>,
    pub help: Option<Help>,
}

/// A tooltip that the parent shows, and what it is about.
#[derive(Clone, Debug, PartialEq)]
pub struct Help {
    pub text: String,
    pub over: Rect,
}

pub struct Insertion {
    pub mark: u32,
    pub rect: Rect,
    pub clip: Rect,
    /// Of the clip, as in `dux_scene::Clip`.
    pub radii: [f64; 4],
    pub opacity: f32,
    pub after: Cmd,
    pub rotation: f64,
    pub scale: f64,
    pub blur: f64,
    pub fade: Option<Fade>,
}

/// Where a list fades at its edges: left, top, right and bottom.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fade {
    pub around: Rect,
    widths: [f64; 4],
    passed: [f64; 4],
}

impl Fade {
    fn distances(&self, r: Rect) -> [f64; 4] {
        let a = self.around;
        [r.x - a.x, r.y - a.y, a.right() - r.right(), a.bottom() - r.bottom()]
    }

    /// How far each edge's fade reaches in.
    pub fn depths(&self) -> [f64; 4] {
        std::array::from_fn(|e| (1. - self.passed[e]).max(0.) * self.widths[e].abs())
    }

    fn touches(&self, r: Rect) -> bool {
        let depths = self.depths();
        let far = self.distances(r);
        (0..4).any(|e| far[e] < depths[e])
    }

    pub fn alpha(&self, at: dux_scene::Point) -> f64 {
        let far = self.distances(Rect::new(at.x, at.y, 0., 0.));
        (0..4).filter(|&e| self.widths[e] != 0.).fold(1., |all, e| {
            let x = (far[e] / self.widths[e].abs() + self.passed[e]).clamp(0., 1.);
            all * if self.widths[e] < 0. { x } else { x * x * (3. - 2. * x) }
        })
    }

    /// The part inside the middle of each fade.
    pub fn middle(&self) -> Rect {
        let [l, t, r, b] = std::array::from_fn(|e| (0.5 - self.passed[e]).max(0.) * self.widths[e].abs());
        Rect::new(self.around.x + l, self.around.y + t, self.around.w - l - r, self.around.h - t - b)
    }
}

impl<S: 'static> Tree<S> {
    pub fn new(
        resources: Rc<RuneText>,
        state: S,
        view: fn(&S, &mut Cx<S>) -> El,
        dark: bool,
        wake: impl Fn() + 'static,
    ) -> Self {
        install_hooks();
        let mut runtime =
            Box::new(Runtime::with_text_hosted(state, view, (1., 1.), Env::new(dark, 1.), Default::default()));
        runtime.core_mut().set_preserve_host_focus(true);
        Self::with_body(Body::Own(runtime), resources, wake)
    }

    /// A tree that a Rune app opened. `state` is only what the parent keeps beside it.
    #[cfg(feature = "surfaces")]
    pub fn hosting(resources: Rc<RuneText>, guest: Guest, state: S, wake: impl Fn() + 'static) -> Self {
        Self::with_body(Body::Guest(guest, state), resources, wake)
    }

    fn with_body(mut body: Body<S>, resources: Rc<RuneText>, wake: impl Fn() + 'static) -> Self {
        body.core_mut().set_srgb_blend(true);
        Self {
            body,
            residency: resources.residency(wake),
            resources,
            last: None,
            slots: 0,
            regions: Default::default(),
            rows: Default::default(),
            hands_help: false,
            scale: 1.,
            motion: false,
        }
    }

    /// A notch of the wheel lands at once instead of gliding there.
    pub fn land_notches(&mut self) {
        self.body.core_mut().set_wheel_glide(false);
    }

    /// Call `tick` on each frame. It tells whether the view has to draw again.
    pub fn tick_with(&mut self, tick: fn(&mut S, f64, &mut rune::Tx) -> bool) {
        match &mut self.body {
            Body::Own(rt) => rt.poll = Some(tick),
            #[cfg(feature = "surfaces")]
            Body::Guest(..) => {}
        }
    }

    /// Leave tooltips to the parent.
    pub fn hand_help(&mut self) {
        self.hands_help = true;
    }

    /// Reserve descending effect marks from u32::MAX for display lists supplied by the parent.
    pub fn reserve_slots(&mut self, count: u32) {
        self.slots = count;
    }

    pub fn state(&self) -> &S {
        match &self.body {
            Body::Own(rt) => &rt.state,
            #[cfg(feature = "surfaces")]
            Body::Guest(_, state) => state,
        }
    }

    fn state_mut(&mut self) -> &mut S {
        match &mut self.body {
            Body::Own(rt) => &mut rt.state,
            #[cfg(feature = "surfaces")]
            Body::Guest(_, state) => state,
        }
    }

    /// Where the last frame drew the element with this key.
    pub fn place_of(&self, key: &str) -> Option<Rect> {
        let ([x, y, w, h], _) = self.core().presented(key)?;
        Some(Rect::new(x.into(), y.into(), w.into(), h.into()))
    }

    pub fn drain<T>(&mut self, take: impl FnOnce(&mut S) -> T) -> T {
        take(self.state_mut())
    }

    pub fn change(&mut self, f: impl FnOnce(&mut S)) {
        f(self.state_mut());
        self.body.core_mut().invalidate();
    }

    pub fn update(&mut self, change: impl FnOnce(&mut S, &mut rune::Tx)) {
        match &mut self.body {
            Body::Own(rt) => rt.update(change),
            #[cfg(feature = "surfaces")]
            Body::Guest(guest, state) => guest.update(|tx| change(state, tx)),
        }
    }

    pub fn appearance(&mut self, dark: bool, reduced_motion: bool) {
        self.body.core_mut().set_system_dark(dark);
        self.body.core_mut().set_system_reduced_motion(reduced_motion);
        self.update(|_, tx| tx.instant());
    }

    pub fn core(&self) -> &RuntimeCore {
        self.body.core()
    }

    fn lend<T>(&mut self, run: impl FnOnce(&mut Body<S>) -> T) -> T {
        let keeps_text = self.body.keeps_text();
        self.resources.with_native(
            &mut self.body,
            keeps_text,
            |body| {
                let core = body.core_mut();
                (&mut core.text, &mut core.images)
            },
            run,
        )
    }

    pub fn dispatch<T>(&mut self, f: impl FnOnce(&mut RuntimeCore, &mut dyn AppDriver) -> T) -> T {
        self.lend(|body| body.drive(f))
    }

    #[cfg(feature = "surfaces")]
    pub fn guest(&self) -> Option<&Guest> {
        match &self.body {
            Body::Own(_) => None,
            Body::Guest(guest, _) => Some(guest),
        }
    }

    #[cfg(feature = "surfaces")]
    pub fn guest_mut(&mut self) -> Option<&mut Guest> {
        match &mut self.body {
            Body::Own(_) => None,
            Body::Guest(guest, _) => Some(guest),
        }
    }

    #[cfg(feature = "surfaces")]
    pub fn into_guest(self) -> Option<Guest> {
        match self.body {
            Body::Own(_) => None,
            Body::Guest(guest, _) => Some(guest),
        }
    }

    /// Runs what the app asked for since. `None` for a tree of our own.
    #[cfg(feature = "surfaces")]
    pub fn catch_up(&mut self, now: Instant) -> Option<Showing> {
        self.lend(|body| match body {
            Body::Own(_) => None,
            Body::Guest(guest, _) => Some(guest.catch_up(now)),
        })
    }

    /// Goes on to `now` in this size, and returns the size that the root asks for.
    pub fn step(&mut self, now: Instant, size: Size, scale: f64) -> Size {
        let is_stale = self.residency.take_stale();
        if is_stale {
            (self.regions, self.rows) = Default::default();
        }
        self.scale = scale;
        let (motion, implicit) = self.run(now, size, scale, is_stale, |_, motion, implicit| (motion, implicit));
        self.motion = motion;
        implicit
    }

    /// What the last step drew.
    pub fn frame(&mut self) -> Result<Frame, String> {
        let residency = self.residency.clone();
        let (count, scale, motion, hands_help) = (self.slots, self.scale, self.motion, self.hands_help);
        let (mut regions, mut rows) = (std::mem::take(&mut self.regions), std::mem::take(&mut self.rows));
        let opacity = self.opacity();
        let frame = self.dispatch(|rt, _| {
            let (all, nodes) = (rt.instances(), rt.spatial_nodes());
            let images = rt.paint.keep.get().map_or(&[][..], |cache| &cache.images[..]);
            let record = || residency.record(all, images);
            let tip = if hands_help { rt.help_instance_range() } else { 0..0 };
            let help = hands_help.then(|| help(rt)).flatten();
            let whole = match tip.is_empty() {
                true => regions.paint(rt.draw_chunks(), all, nodes, scale, &residency, record),
                false => None,
            };
            let (paint, insertions) = match whole {
                Some(paint) => (paint, Vec::new()),
                None => {
                    let all = paint::without(all, tip);
                    let placed = paint::positioned(&all, nodes, rt.fade_stops())?;
                    let instances = paint::faded(placed, rt.fade_stops(), rt.layer_scroll_fade_blurs())?;
                    let instances = paint::spared(instances);
                    residency.record(&instances, images);
                    let mut cutter = regions::Cutter::new(std::mem::take(&mut rows), scale, &residency);
                    let split = paint::split(instances, scale, count, |all| cutter.cut(all))?;
                    rows = cutter.made;
                    split
                }
            };
            let paint = match opacity {
                1. => paint,
                _ => dimmed(paint, opacity),
            };
            Ok(Frame { paint, insertions, motion, wake: next_wake(rt), help })
        });
        (self.regions, self.rows) = (regions, rows);
        frame
    }

    fn opacity(&self) -> f32 {
        match &self.body {
            Body::Own(_) => 1.,
            #[cfg(feature = "surfaces")]
            Body::Guest(guest, _) => guest.opacity(),
        }
    }

    fn run<T>(
        &mut self,
        now: Instant,
        size: Size,
        scale: f64,
        is_stale: bool,
        take: impl FnOnce(&RuntimeCore, bool, Size) -> T,
    ) -> T {
        let elapsed = self.last.replace(now).map_or(0., |t| now.saturating_duration_since(t).as_secs_f64());
        let room = (size.w as f32, size.h as f32);
        // Rune clears masks on scale changes (runtime/frame/wakes.rs). Keep the shared atlas out.
        self.body.core_mut().set_viewport(room, scale as f32);
        self.lend(|body| {
            if is_stale {
                body.core_mut().invalidate_rendered_text();
            }
            let (motion, implicit) = match body {
                Body::Own(rt) => (rt.frame_after_gap(elapsed), content_size(rt.core())),
                #[cfg(feature = "surfaces")]
                Body::Guest(guest, _) => guest.frame(now, elapsed, room, scale as f32),
            };
            take(body.core(), motion, implicit)
        })
    }
}

fn next_wake(core: &RuntimeCore) -> Option<Duration> {
    core.next_wake_duration(core.wake_deadline())
}

fn content_size(rt: &RuntimeCore) -> Size {
    let child = rt.tree.root_slot().and_then(|root| rt.tree.first_child(root));
    let (w, h) = child.map(|s| rt.node_size(rt.tree.node(s))).unwrap_or_default();
    Size::new(w.into(), h.into())
}

fn dimmed(paint: Cmd, opacity: f32) -> Cmd {
    let list = Rc::new(DisplayList { cmds: vec![paint] });
    Cmd::Child { transform: Affine::IDENTITY, opacity, list }
}

fn help(core: &RuntimeCore) -> Option<Help> {
    let Tip::Open { target, .. } = &core.pointer.help.state else { return None };
    let (text, _) = core.help_tooltip()?;
    let [l, t, r, b] = core.drawn_box(core.node_index(&target.path)?).map(f64::from);
    Some(Help { text: text.to_owned(), over: Rect::new(l, t, r - l, b - t) })
}

fn install_hooks() {
    static INIT: std::sync::Once = std::sync::Once::new();
    INIT.call_once(|| {
        rune_runtime_paint::register_paint_hooks();
        rune_runtime_a11y::register_a11y_hooks();
        rune::hooks::register_text(rune::hooks::TextHooks {
            primary_extents: rune_text::primary_extents,
            add_font_checked: rune_text::full_faces::add_font_checked,
            add_static_font_checked: rune_text::full_faces::add_static_font_checked,
            add_font_with_checked: rune_text::full_faces::add_font_with_checked,
            add_static_font_with_checked: rune_text::full_faces::add_static_font_with_checked,
        });
    });
}

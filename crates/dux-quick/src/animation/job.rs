use super::*;
use crate::{
    clock, easing,
    item::{self, item as i},
    motion,
};
use dux_engine::value::Easing;
use dux_engine::{Atom, CustomValue, Ty, coerce, create::Pos, flag, types::PropTy};
use dux_scene::{Point, Size};
use std::time::{Duration, Instant};

class! {
    pub(crate) SCRIPT_STRING "QQmlScriptString", mod script_string {
        kind: Kind::Abstract("");
        state: |_| Rc::new(Script::default());
    }
}

#[derive(Default)]
pub(crate) struct Script(RefCell<Option<(Rc<CustomValue>, Pos)>>);
impl Native for Script {
    fn custom_at(&self, _: &Obj, _: Atom, value: CustomValue, pos: Pos) {
        self.0.replace(Some((Rc::new(value), pos)));
    }
}
impl Script {
    pub(crate) fn declaration(o: &Obj, slot: Slot) -> Option<(Rc<CustomValue>, Pos)> {
        if !o.has_group(slot) {
            return None;
        }
        o.group(slot)?.state::<Self>()?.0.borrow().clone()
    }
    pub(crate) fn run(o: &Obj) {
        if let Some(slot) = o.ty().slot(Atom::new("script"))
            && let Some((v, _)) = Self::declaration(o, slot)
            && let CustomValue::Script { scope, func } = &*v
        {
            scope.run_handler(*func, &[])
        }
    }
}

/// A possible endpoint supplied by a Behavior, a state or a view.
pub(crate) struct Change {
    pub target: Obj,
    pub slot: Slot,
    pub field: Option<Atom>,
    pub to: Value,
    pub used: bool,
    pub anchor: bool,
}
impl Change {
    pub fn new(target: &Obj, slot: Slot, to: Value) -> Self {
        Self { target: target.clone(), slot, field: None, to, used: false, anchor: false }
    }
}

#[derive(Default)]
pub(crate) struct Playback(RefCell<Option<Rc<Run>>>);

struct Run {
    job: Job,
    last: Cell<Instant>,
    subscription: RefCell<Option<clock::Subscription>>,
    cancelled: Cell<bool>,
    done: RefCell<Option<Box<dyn FnOnce()>>>,
}

impl Playback {
    /// Whether it goes on. `done` may have started another run by then.
    pub fn start(&self, e: &Engine, mut job: Job, done: impl FnOnce() + 'static) -> bool {
        self.stop();
        job.is_whole = true;
        let now = clock::now(e);
        let run = Rc::new(Run {
            job,
            last: Cell::new(now),
            subscription: RefCell::default(),
            cancelled: Cell::new(false),
            done: RefCell::new(Some(Box::new(done))),
        });
        self.0.replace(Some(run.clone()));
        run.advance(now, false);
        let goes_on = !run.cancelled.get();
        if goes_on {
            run.listen(e);
        }
        goes_on
    }
    /// Motion jobs are replaced when a Behavior changes course. Carry its
    /// speed across, unless a synchronous reversal should snap immediately.
    pub fn carry_velocity(&self, job: &mut Job) -> bool {
        let run = self.0.borrow();
        let Some(old) = run.as_ref().filter(|r| !r.cancelled.get()) else { return true };
        let (Kind::Tracks(before, _, _), Kind::Tracks(after, _, _)) = (&old.job.kind, &mut job.kind) else {
            return true;
        };
        for (src, dst) in before.iter().zip(after) {
            match (src.physics.get(), dst.physics.get()) {
                (Physics::Spring(_, s), Physics::Spring(..)) => dst.velocity = s.velocity,
                (Physics::Smooth(_, s), Physics::Smooth(p, _)) => {
                    if p.reversing_mode == motion::ReversingMode::Sync && (dst.to.number() - s.value) * s.velocity < 0.
                    {
                        return false;
                    }
                    dst.velocity = s.velocity;
                }
                _ => {}
            }
        }
        true
    }
    pub fn active(&self) -> bool {
        self.0.borrow().as_ref().is_some_and(|r| !r.cancelled.get())
    }
    pub fn stop(&self) {
        if let Some(run) = self.0.take() {
            run.cancelled.set(true);
            run.subscription.take();
        }
    }
    pub fn pause(&self) {
        if let Some(run) = self.0.borrow().as_ref() {
            run.subscription.take();
        }
    }
    pub fn resume(&self, e: &Engine) {
        let run = self.0.borrow().clone();
        if let Some(run) = run
            && !run.cancelled.get()
        {
            run.last.set(clock::now(e));
            run.listen(e);
        }
    }
    pub fn complete(&self) {
        let run = self.0.borrow().clone();
        if let Some(run) = run {
            run.advance(run.last.get(), true);
        }
    }
    pub fn end_loop(&self) {
        if let Some(run) = self.0.borrow().as_ref() {
            run.job.loops.set(1);
            run.subscription.borrow().iter().for_each(clock::Subscription::moved);
        }
    }
}
impl Run {
    fn listen(self: &Rc<Self>, e: &Engine) {
        let weak = Rc::downgrade(self);
        let own = weak.clone();
        let sub = clock::subscribe_due(
            e,
            move |now| {
                if let Some(run) = weak.upgrade() {
                    run.advance(now, false)
                }
            },
            move |tick| own.upgrade()?.due(tick),
        );
        self.subscription.replace(Some(sub));
    }
    fn due(&self, tick: Instant) -> Option<Instant> {
        match self.job.next() {
            Next::Never => None,
            Next::Frame => Some(tick),
            Next::After(ms) => self.last.get().checked_add(Duration::from_millis(ms.into())),
        }
    }
    fn advance(&self, now: Instant, finish: bool) {
        if self.cancelled.get() {
            return;
        }
        let last = self.last.get();
        let ms = now.saturating_duration_since(last).as_millis().min(u32::MAX as u128) as u32;
        self.last.set(last + Duration::from_millis(ms as u64));
        let frame = match finish {
            true => Frame::Finish,
            false if ms > clock::STALLED.as_millis() as u32 => Frame::Late,
            false => Frame::InTime,
        };
        if self.job.step(ms, frame, &self.cancelled).is_some() && !self.cancelled.replace(true) {
            self.subscription.take();
            let done = self.done.take();
            if let Some(done) = done {
                done();
            }
        }
    }
}

pub(crate) struct Job {
    kind: Kind,
    elapsed: Cell<u32>,
    done: Cell<bool>,
    loops: Cell<i32>,
    repeat: i32,
    reverse: bool,
    /// Ended in an earlier frame of this loop.
    passed: Cell<bool>,
    /// The whole of what plays, not a part of it.
    is_whole: bool,
}
/// What holds for a whole frame, however little of it is left for a job.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Frame {
    InTime,
    /// Longer than frames get while they come. Only then are loops left out.
    Late,
    /// To a place on the way, for a controller. Scripts are only counted, and no loop with one is left out.
    Seek,
    /// Ends everything now.
    Finish,
}
/// Why a job starts over.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Again {
    Seek,
    /// The next loop of all that plays.
    Loop,
    /// The next loop of a group in it. A Transition plays its animations as one group.
    InnerLoop,
}
/// When something other than what is seen changes next.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Next {
    /// The end of a spring isn't known ahead.
    Frame,
    After(u32),
    Never,
}
enum Kind {
    Parallel(Vec<Job>),
    Sequence(Vec<Job>),
    /// And how often a seek went past it, now and the time before.
    Script(WeakObj, Option<crate::view_transition::Snapshot>, Cell<(u32, u32)>),
    Parent(WeakObj, WeakObj),
    Tracks(Vec<Track>, u32, Rc<Easing>),
    Pause(u32),
    Path(Box<path::Run>),
}

struct Track {
    target: WeakObj,
    slot: Slot,
    field: Option<Atom>,
    from: RefCell<Option<Value>>,
    implicit: bool,
    render: Option<crate::animator::Render>,
    to: Value,
    rotation: motion::Rotation,
    physics: Cell<Physics>,
    velocity: f64,
}
#[derive(Clone, Copy, Default)]
enum Physics {
    #[default]
    None,
    Spring(motion::Spring, motion::SpringState),
    Smooth(motion::Smoothed, motion::SmoothState),
}

pub(super) fn ease(e: &Easing, t: f64) -> f64 {
    easing::Easing {
        kind: easing::Type::ALL.get(e.kind as usize).copied().unwrap_or_default(),
        amplitude: e.amplitude,
        period: e.period,
        overshoot: e.overshoot,
        spline: e.bezier.as_chunks::<6>().0,
    }
    .value(t)
}

impl Job {
    fn new(kind: Kind, repeat: i32) -> Self {
        Self {
            kind,
            elapsed: Cell::new(0),
            done: Cell::new(repeat == 0),
            loops: Cell::new(repeat),
            repeat,
            reverse: false,
            passed: Cell::new(false),
            is_whole: false,
        }
    }
    pub fn parallel(jobs: Vec<Job>) -> Self {
        Self::new(Kind::Parallel(jobs), 1)
    }
    pub fn build(o: &Obj, changes: &mut [Change], fallback: Option<&Obj>, reverse: bool) -> Self {
        let loops = o.num(a::LOOPS) as i32;
        let kind = if o.is_class(&ANIMATION_GROUP) {
            let mut children = o.objects(group::ANIMATIONS);
            if reverse && o.is_class(&SEQUENTIAL) {
                children.reverse();
            }
            let build_children =
                |changes: &mut [Change]| children.iter().map(|c| Self::build(c, changes, fallback, reverse)).collect();
            if o.is_class(&PARENT_ANIMATION) {
                let target = o.obj(parent::TARGET);
                let mut before = Vec::new();
                let mut after = Vec::new();
                let via = o.obj(parent::VIA);
                let mut moves = Vec::new();
                for c in changes.iter_mut().filter(|c| {
                    c.slot == i::PARENT && item::is_item(&c.target) && target.as_ref().is_none_or(|t| *t == c.target)
                }) {
                    c.used = true;
                    moves.push((c.target.clone(), c.to.as_object()));
                }
                if moves.is_empty()
                    && let Some(t) = target
                    && let Some(p) = o.obj(parent::NEW_PARENT)
                {
                    moves.push((t, Some(p)))
                }
                for (child, dest) in moves {
                    let step = |p: Option<Obj>| {
                        Self::new(Kind::Parent(child.downgrade(), p.map(|p| p.downgrade()).unwrap_or_default()), 1)
                    };
                    if let Some(via) = &via {
                        if let Some(m) = dest.as_ref().and_then(|dest| item::map(dest, Some(via))) {
                            let end = |s| {
                                changes
                                    .iter()
                                    .find(|c| c.target == child && c.slot == s)
                                    .map_or_else(|| child.num(s), |c| c.to.number())
                            };
                            let p = map_origin(&child, m, end(i::X), end(i::Y));
                            for c in changes.iter_mut().filter(|c| c.target == child) {
                                match c.slot {
                                    i::X => c.to = p.x.into(),
                                    i::Y => c.to = p.y.into(),
                                    _ => {}
                                }
                            }
                        }
                        before.push(step(Some(via.clone())));
                        after.push(step(dest));
                    } else {
                        before.push(step(dest));
                    }
                }
                before.push(Self::parallel(build_children(changes)));
                before.append(&mut after);
                Kind::Sequence(before)
            } else if o.is_class(&SEQUENTIAL) {
                Kind::Sequence(build_children(changes))
            } else {
                Kind::Parallel(build_children(changes))
            }
        } else if o.is_class(&PATH_ANIMATION) {
            path::Run::new(o, changes, fallback, reverse).map_or(Kind::Pause(0), |run| Kind::Path(Box::new(run)))
        } else if o.is_class(&SCRIPT_ACTION) {
            let name = o.string(script::NAME);
            if !name.is_empty()
                && let Some(change) = changes
                    .iter_mut()
                    .find(|c| c.target.is_class(&crate::states::STATE_SCRIPT) && c.to.as_str() == Some(&name))
            {
                change.used = true;
                Kind::Script(change.target.downgrade(), None, Cell::default())
            } else {
                Kind::Script(o.downgrade(), crate::view_transition::Snapshot::capture(o), Cell::default())
            }
        } else if o.is_class(&PAUSE) {
            Kind::Pause(o.num(pause::DURATION) as u32)
        } else {
            tracks(o, changes, fallback, reverse)
        };
        Self { reverse, ..Self::new(kind, loops) }
    }
    pub fn duration(&self) -> u32 {
        // An endless one counts once, and one without loops not at all.
        self.loop_duration().saturating_mul(self.repeat.max(-1).unsigned_abs())
    }
    fn loop_duration(&self) -> u32 {
        match &self.kind {
            Kind::Sequence(jobs) => jobs.iter().map(Self::duration).fold(0, u32::saturating_add),
            Kind::Parallel(jobs) => jobs.iter().map(Self::duration).max().unwrap_or(0),
            Kind::Tracks(_, d, _) | Kind::Pause(d) => *d,
            Kind::Path(run) => run.duration,
            _ => 0,
        }
    }
    /// Whether when it ends depends on how it moves.
    fn is_physical(&self) -> bool {
        self.repeat != 0
            && match &self.kind {
                Kind::Sequence(jobs) | Kind::Parallel(jobs) => jobs.iter().any(Self::is_physical),
                Kind::Tracks(tracks, _, _) => tracks.iter().any(Track::is_physical),
                _ => false,
            }
    }
    fn next(&self) -> Next {
        if self.done.get() {
            return Next::After(0);
        }
        if self.loops.get() < 0 && !self.acts() {
            return Next::Never;
        }
        let left = |duration: u32| Next::After(duration.saturating_sub(self.elapsed.get()));
        let mut open = match &self.kind {
            Kind::Sequence(jobs) | Kind::Parallel(jobs) => jobs.iter().filter(|j| !j.done.get()),
            Kind::Script(..) | Kind::Parent(..) => return Next::After(0),
            Kind::Path(run) => return left(run.duration),
            Kind::Tracks(tracks, d, _) => {
                return if tracks.iter().any(Track::is_physical) { Next::Frame } else { left(*d) };
            }
            Kind::Pause(d) => return left(*d),
        };
        let next = if matches!(self.kind, Kind::Sequence(_)) {
            open.next().map(Self::next)
        } else {
            open.map(Self::next).min()
        };
        next.unwrap_or(Next::After(0))
    }
    /// Whether it does more than move things.
    fn acts(&self) -> bool {
        self.repeat != 0
            && match &self.kind {
                Kind::Sequence(jobs) | Kind::Parallel(jobs) => jobs.iter().any(Self::acts),
                Kind::Script(..) | Kind::Parent(..) => true,
                Kind::Tracks(tracks, d, _) => *d == 0 && !tracks.iter().any(Track::is_physical),
                Kind::Pause(_) | Kind::Path(_) => false,
            }
    }
    /// An implicit `from` is read anew in the next loop of all that plays, except by what ended in the very frame that
    /// loop began in and by an animation with loops of its own, wherever it is. The loop of an inner group goes from
    /// where its first did. All as in Qt.
    fn rewind(&self, why: Again, is_stale: bool) {
        let (completed, passed) = (self.done.replace(self.repeat == 0), self.passed.replace(false));
        let is_stale = is_stale
            || match why {
                Again::Seek => completed,
                Again::Loop => passed,
                Again::InnerLoop => false,
            };
        self.elapsed.set(0);
        self.loops.set(self.repeat);
        match &self.kind {
            Kind::Sequence(jobs) | Kind::Parallel(jobs) => jobs.iter().for_each(|j| j.rewind(why, is_stale)),
            Kind::Tracks(tracks, _, _) => {
                let is_new_loop = why != Again::Seek;
                let is_stale = is_stale && (self.repeat == 1 || !is_new_loop);
                for t in tracks.iter().filter(|t| t.implicit && (is_stale || is_new_loop && t.is_physical())) {
                    t.from.take();
                }
            }
            _ => {}
        }
    }
    /// For an AnimationController. As in Qt it covers a single loop, whatever `loops` says. An endless animation in it
    /// counts as one loop too, or it would have no end.
    pub fn once(mut self) -> Self {
        fn bound(job: &mut Job) {
            if job.repeat < 0 {
                job.repeat = 1;
            }
            if let Kind::Sequence(jobs) | Kind::Parallel(jobs) = &mut job.kind {
                jobs.iter_mut().for_each(bound);
            }
        }
        self.repeat = 1;
        bound(&mut self);
        self.rewind(Again::Seek, false);
        self
    }
    /// The values come from the start each time. After them the scripts run that it goes past since the last seek, which
    /// went to `from`, or those it goes back behind, the last first.
    pub fn seek(&self, from: u32, t: u32) {
        self.rewind(Again::Seek, false);
        self.step(t, Frame::Seek, &Cell::new(false));
        let mut passed = Vec::new();
        self.passed(&mut passed);
        if t < from {
            passed.reverse();
        }
        passed.into_iter().for_each(Self::run_script);
    }
    fn passed<'a>(&'a self, all: &mut Vec<&'a Self>) {
        match &self.kind {
            Kind::Sequence(jobs) | Kind::Parallel(jobs) => jobs.iter().for_each(|j| j.passed(all)),
            Kind::Script(_, _, passes) => {
                let (now, before) = passes.get();
                passes.set((0, now));
                if now != before {
                    all.push(self);
                }
            }
            _ => {}
        }
    }
    fn run_script(&self) {
        if let Kind::Script(o, view, _) = &self.kind
            && let Some(o) = o.upgrade()
        {
            if let Some(view) = view {
                view.apply(&o);
            }
            Script::run(&o);
        }
    }
    /// Leaves out `loops` whole ones of those to come, but never the last. Says how many it were.
    fn skip(&self, loops: u32) -> u32 {
        let left = self.loops.get();
        if left < 0 {
            return loops;
        }
        let loops = loops.min((left - 1).max(0) as u32);
        self.loops.set(left - loops as i32);
        loops
    }
    /// The part of `end` that is left without the loops it goes past.
    #[cold]
    fn skip_to(&self, end: u32, duration: u32) -> u32 {
        end.checked_div(duration).map_or(end, |loops| end - self.skip(loops) * duration)
    }
    /// Returns the unused part of this frame. One can cross several boundaries and runs every ScriptAction on its way in
    /// order. Of an animation that missed whole loops, a late one runs, as Qt does, the rest of the loop it was in and
    /// then the one it is in by now, or the last. Making up for each would take the longer the later it is.
    fn step(&self, mut ms: u32, frame: Frame, cancelled: &Cell<bool>) -> Option<u32> {
        let finish = frame == Frame::Finish;
        if self.done.get() {
            self.passed.set(true);
            return Some(ms);
        }
        loop {
            if cancelled.get() {
                return None;
            }
            let left = match &self.kind {
                Kind::Sequence(children) => {
                    let mut left = ms;
                    for c in children {
                        left = c.step(left, frame, cancelled)?;
                    }
                    left
                }
                Kind::Parallel(children) => {
                    let mut left = Some(ms);
                    for c in children {
                        let rest = c.step(ms, frame, cancelled);
                        left = left.zip(rest).map(|(a, b)| a.min(b));
                    }
                    left?
                }
                Kind::Script(_, _, passes) => {
                    self.done.set(true);
                    if frame == Frame::Seek {
                        passes.update(|(now, before)| (now + 1, before));
                    } else {
                        self.run_script();
                    }
                    ms
                }
                Kind::Parent(o, p) => {
                    if let Some(o) = o.upgrade() {
                        reparent(&o, p.upgrade().as_ref());
                    }
                    ms
                }
                Kind::Path(run) => {
                    let mut end = self.elapsed.get().saturating_add(ms);
                    if end >= run.duration && !finish {
                        end = self.skip_to(end, run.duration);
                    }
                    self.elapsed.set(end);
                    run.sample(if finish { run.duration } else { end.min(run.duration) });
                    if !finish && end < run.duration {
                        return None;
                    }
                    end.saturating_sub(run.duration)
                }
                Kind::Tracks(_, d, _) | Kind::Pause(d) => {
                    let mut end = self.elapsed.get().saturating_add(ms);
                    // What only moves is just where it is by now, whichever ends of loops it came by.
                    if end >= *d && !finish {
                        end = self.skip_to(end, *d);
                    }
                    let first = self.elapsed.get() == 0;
                    self.elapsed.set(end);
                    let mut done = finish || end >= *d;
                    if let Kind::Tracks(tracks, _, e) = &self.kind {
                        let t = if done {
                            1.
                        } else {
                            let p = end as f64 / *d as f64;
                            if self.reverse { 1. - ease(e, 1. - p) } else { ease(e, p) }
                        };
                        for track in tracks {
                            if cancelled.get() {
                                return None;
                            }
                            if let Some(rest) = track.sample(t, ms, first, finish) {
                                done &= rest;
                            }
                        }
                    }
                    if !done {
                        return None;
                    }
                    if let Kind::Tracks(tracks, _, _) = &self.kind
                        && tracks.first().is_some_and(Track::is_physical)
                    {
                        0
                    } else {
                        end.saturating_sub(*d)
                    }
                }
            };
            let loops = self.loops.get();
            // What takes no time has a single loop, in Qt too. A spring at its target takes none either, but a script may
            // set the value back and have the next loop move it.
            if finish || loops == 1 || (left == ms && !self.is_physical()) {
                self.done.set(true);
                return Some(left);
            }
            self.rewind(if self.is_whole { Again::Loop } else { Again::InnerLoop }, false);
            self.loops.set(if loops < 0 { loops } else { loops - 1 });
            // The next frame begins the next loop, or all of those that take no time would run in this one.
            if left == 0 && self.is_physical() {
                return None;
            }
            ms = if (frame == Frame::Late || frame == Frame::Seek && !self.acts()) && !self.is_physical() {
                self.skip_to(left, self.loop_duration())
            } else {
                left
            };
        }
    }
}

fn map_origin(child: &Obj, m: crate::projection::Projection, x: f64, y: f64) -> Point {
    let origin = item::origin(child);
    let p = m.map(Point::new(x + origin.x, y + origin.y));
    Point::new(p.x - origin.x, p.y - origin.y)
}

pub(crate) fn reparent(child: &Obj, parent: Option<&Obj>) {
    let transform = item::parent_item(child).and_then(|p| item::map(&p, parent));
    let point = Point::new(child.num(i::X), child.num(i::Y));
    item::set_parent_item(child, parent);
    if let Some(m) = transform {
        let [a, b, c, d, _, _] = m.0;
        if m.affine().is_none() || (a - d).abs() > 1e-6 || (b + c).abs() > 1e-6 {
            child.warn("Unable to preserve appearance under a non-uniform transform");
            return;
        }
        let p = map_origin(child, m, point.x, point.y);
        let scale = child.num(i::SCALE) * a.hypot(b);
        let rotation = child.num(i::ROTATION) + b.atan2(a).to_degrees();
        child.set_together(&[
            (i::X, p.x.into()),
            (i::Y, p.y.into()),
            (i::SCALE, scale.into()),
            (i::ROTATION, rotation.into()),
        ]);
    }
}

fn tracks(o: &Obj, changes: &mut [Change], fallback: Option<&Obj>, reverse: bool) -> Kind {
    let mut targets = Vec::new();
    let mut exclude = Vec::new();
    let mut names = Vec::new();
    let mut from = None;
    let mut to = None;
    let mut duration = 0;
    let mut curve = Value::Undefined;
    let mut direction = 0;
    let anim = state(o);
    if o.is_class(&ANCHOR_ANIMATION) {
        targets = o.objects(anchor::TARGETS);
        duration = o.num(anchor::DURATION) as u32;
        curve = o.get(anchor::EASING);
    } else if o.is_class(&ANIMATOR) {
        targets.extend(o.obj(animator::TARGET));
        let name = if o.is_class(&X_ANIMATOR) {
            "x"
        } else if o.is_class(&Y_ANIMATOR) {
            "y"
        } else if o.is_class(&SCALE_ANIMATOR) {
            "scale"
        } else if o.is_class(&OPACITY_ANIMATOR) {
            "opacity"
        } else if o.is_class(&ROTATION_ANIMATOR) {
            direction = o.num(rotation_animator::DIRECTION) as i32;
            "rotation"
        } else {
            &o.string(uniform::UNIFORM)
        };
        names.push(name.to_string());
        duration = o.num(animator::DURATION) as u32;
        curve = o.get(animator::EASING);
        from = anim.from.get().then(|| o.get(animator::FROM));
        to = anim.to.get().then(|| o.get(animator::TO));
    } else {
        let action = o.is_class(&PROPERTY_ACTION);
        let (target, property, properties, many, except) = if action {
            (action::TARGET, action::PROPERTY, action::PROPERTIES, action::TARGETS, action::EXCLUDE)
        } else {
            (p::TARGET, p::PROPERTY, p::PROPERTIES, p::TARGETS, p::EXCLUDE)
        };
        targets = o.objects(many);
        targets.extend(o.obj(target));
        exclude = o.objects(except);
        for s in [property, properties] {
            names.extend(o.string(s).split(',').map(str::trim).filter(|n| !n.is_empty()).map(str::to_owned));
        }
        if action {
            let value = o.get(action::VALUE);
            if !matches!(value, Value::Undefined) {
                to = Some(value)
            }
        } else {
            if o.is_class(&ROTATION_ANIMATION) {
                direction = o.num(rotation::DIRECTION) as i32;
            }
            from = anim.from.get().then(|| o.get(p::FROM));
            to = anim.to.get().then(|| o.get(p::TO));
            duration = o.num(p::DURATION) as u32;
            curve = o.get(p::EASING);
        }
    }
    let physics = if o.is_class(&SPRING_ANIMATION) {
        duration = 0;
        Physics::Spring(
            motion::Spring {
                spring: o.num(spring::SPRING),
                damping: o.num(spring::DAMPING),
                mass: o.num(spring::MASS),
                epsilon: o.num(spring::EPSILON),
                modulus: o.num(spring::MODULUS),
                velocity: o.num(spring::VELOCITY),
            },
            Default::default(),
        )
    } else if o.is_class(&SMOOTHED_ANIMATION) {
        duration = 0;
        Physics::Smooth(
            motion::Smoothed {
                velocity: o.num(smoothed::VELOCITY),
                duration_ms: o.num(p::DURATION) as i32,
                maximum_easing_time_ms: o.num(smoothed::MAXIMUM_EASING_TIME) as i32,
                reversing_mode: match o.num(smoothed::REVERSING_MODE) as i32 {
                    1 => motion::ReversingMode::Immediate,
                    2 => motion::ReversingMode::Sync,
                    _ => motion::ReversingMode::Eased,
                },
            },
            Default::default(),
        )
    } else {
        Physics::None
    };
    let rotation = match direction {
        1 => motion::Rotation::Shortest,
        2 => motion::Rotation::Clockwise,
        3 => motion::Rotation::Counterclockwise,
        _ => motion::Rotation::Numerical,
    };
    let mut tracks = Vec::new();
    if reverse {
        std::mem::swap(&mut from, &mut to);
    }
    let mut add = |target: &Obj, slot: Slot, field: Option<Atom>, dest: Value| {
        let ty = &target.ty().props[slot].ty;
        let convert = |v: Value| if field.is_some() { v } else { coerce::to(o.engine(), ty, v).unwrap_or_else(|v| v) };
        let end = convert(to.clone().unwrap_or(dest));
        tracks.push(Track {
            target: target.downgrade(),
            slot,
            field,
            from: RefCell::new(from.clone().map(convert)),
            implicit: from.is_none(),
            render: (o.is_class(&ANIMATOR) && item::is_item(target))
                .then(|| crate::animator::Render::new(target, slot)),
            to: end,
            rotation,
            physics: Cell::new(physics),
            velocity: 0.,
        });
    };
    for c in changes.iter_mut() {
        if !targets.is_empty() && !targets.contains(&c.target) || exclude.contains(&c.target) {
            continue;
        }
        if c.target.is_class(&crate::states::STATE_SCRIPT) {
            continue;
        }
        let prop = &c.target.ty().props[c.slot];
        if !names.is_empty()
            && !names.iter().any(|n| match c.field {
                None => Atom::new(n) == prop.name,
                Some(field) => {
                    n.split_once('.').is_some_and(|(p, f)| Atom::new(p) == prop.name && Atom::new(f) == field)
                }
            })
        {
            continue;
        }
        if o.is_class(&ANCHOR_ANIMATION) && !c.anchor {
            continue;
        }
        if names.is_empty() {
            if o.is_class(&NUMBER_ANIMATION)
                && c.field.is_none()
                && !matches!(prop.ty, PropTy::Native(Ty::Real | Ty::Int | Ty::Var))
            {
                continue;
            }
            if o.is_class(&COLOR_ANIMATION) && !matches!(c.to, Value::Color(_)) {
                continue;
            }
            if o.is_class(&ROTATION_ANIMATION) && prop.name != Atom::new("rotation") {
                continue;
            }
            if o.is_class(&VECTOR_ANIMATION) && !matches!(c.to, Value::Vec3(_)) {
                continue;
            }
        }
        c.used = true;
        add(&c.target, c.slot, c.field, c.to.clone());
    }
    if targets.is_empty() {
        targets.extend(fallback.cloned());
    }
    if names.is_empty() && changes.is_empty() {
        if o.is_class(&ROTATION_ANIMATION) {
            names.push("rotation".into())
        }
        if o.is_class(&COLOR_ANIMATION) {
            names.push("color".into())
        }
    }
    if to.is_some() {
        // exclude filters implicit state actions. Explicit targets with a
        // destination of their own are independent of that selection.
        for target in &targets {
            for name in &names {
                if let Some((obj, slot, field)) = resolve(target, name) {
                    if is_readonly(target, name, &obj, slot) {
                        o.warn(&format!("Cannot animate read-only property \"{name}\""));
                        continue;
                    }
                    if !changes.iter().any(|c| c.used && c.target == obj && c.slot == slot && c.field == field) {
                        add(&obj, slot, field, Value::Undefined);
                    }
                } else {
                    o.warn(&format!("Cannot animate non-existent property \"{name}\""))
                }
            }
        }
    }
    let curve = if let Value::Easing(e) = curve { e } else { Rc::default() };
    Kind::Tracks(tracks, duration, curve)
}

pub(crate) fn resolve(target: &Obj, path: &str) -> Option<(Obj, Slot, Option<Atom>)> {
    let mut target = target.clone();
    let mut parts = path.split('.').peekable();
    while let Some(p) = parts.next() {
        let s = target.ty().slot(Atom::new(p))?;
        if parts.peek().is_none() {
            if let Some(a) = target.alias(s) {
                return Some((a.obj.upgrade()?, a.slot?, a.field));
            }
            return Some((target, s, None));
        }
        if let Some(obj) = target.obj(s) {
            target = obj;
        } else {
            let field = Atom::new(parts.next()?);
            dux_engine::valuetype::get(&target.get(s), field)?;
            return Some((target, s, Some(field)));
        }
    }
    None
}

/// Whether a document can't change what `path` leads to, be it the property or the alias of that name. A list of objects
/// takes others all the same.
pub(crate) fn is_readonly(from: &Obj, path: &str, o: &Obj, slot: Slot) -> bool {
    let is = |o: &Obj, slot: Slot| {
        let prop = &o.ty().props[slot];
        prop.has(flag::READONLY) && !matches!(prop.ty, PropTy::ListOf(_))
    };
    is(o, slot) || from.ty().slot(Atom::new(path)).is_some_and(|slot| is(from, slot))
}

impl Track {
    fn is_physical(&self) -> bool {
        !matches!(self.physics.get(), Physics::None)
    }
    fn sample(&self, t: f64, ms: u32, first: bool, finish: bool) -> Option<bool> {
        let Some(o) = self.target.upgrade() else { return Some(true) };
        let get = || {
            let v = o.get(self.slot);
            self.field.and_then(|f| dux_engine::valuetype::get(&v, f)).unwrap_or(v)
        };
        if self.from.borrow().is_none() {
            let v = get();
            self.from.replace(Some(v));
        }
        let from = self.from.borrow().clone().unwrap();
        let mut done = None;
        let mut value = match self.physics.get() {
            _ if finish => self.to.clone(),
            Physics::Spring(p, mut s) => {
                if first {
                    s = motion::SpringState::new(from.number());
                    s.velocity = self.velocity;
                }
                done = Some(s.advance(p, self.to.number(), ms));
                self.physics.set(Physics::Spring(p, s));
                s.value.into()
            }
            Physics::Smooth(p, mut s) => {
                if first {
                    s = motion::SmoothState::new(from.number());
                    s.velocity = self.velocity;
                    s.retarget(p, self.to.number());
                }
                done = Some(s.advance(ms));
                self.physics.set(Physics::Smooth(p, s));
                s.value.into()
            }
            Physics::None => interpolate(&from, &self.to, t, self.rotation),
        };
        if let Some(f) = self.field {
            value = dux_engine::valuetype::set(&o.get(self.slot), f, &value)?;
        } else if matches!(o.ty().props[self.slot].ty, PropTy::Native(Ty::Int)) {
            value = Value::Number(value.number().round());
        }
        if let Some(render) = &self.render {
            if t != 1. && !finish {
                render.set(&o, value.number());
                return done;
            }
            render.clear(&o);
        }
        o.set(self.slot, value);
        done
    }
}

fn interpolate(a: &Value, b: &Value, t: f64, r: motion::Rotation) -> Value {
    if t == 1. {
        return b.clone();
    }
    let n = |x, y| motion::number(x, y, t);
    fn vector<const N: usize>(x: [f32; N], y: [f32; N], t: f64) -> [f32; N] {
        motion::vector(x.map(f64::from), y.map(f64::from), t).map(|n| n as f32)
    }
    match (a, b) {
        (Value::Number(a), Value::Number(b)) => motion::rotation(*a, *b, t, r).into(),
        (Value::Color(a), Value::Color(b)) => Value::Color(motion::color(*a, *b, t)),
        (Value::Rect(a), Value::Rect(b)) => Value::rect(motion::rect(**a, **b, t)),
        (Value::Point(a), Value::Point(b)) => Value::Point(Point::new(n(a.x, b.x), n(a.y, b.y))),
        (Value::IntSize(a), Value::IntSize(b)) => Value::IntSize(Size::new(n(a.w, b.w).round(), n(a.h, b.h).round())),
        (Value::Size(a), Value::Size(b)) => Value::Size(Size::new(n(a.w, b.w), n(a.h, b.h))),
        (Value::Vec2(a), Value::Vec2(b)) => Value::Vec2(vector(*a, *b, t)),
        (Value::Vec3(a), Value::Vec3(b)) => Value::Vec3(vector(*a, *b, t)),
        (Value::Vec4(a), Value::Vec4(b)) => Value::Vec4(vector(*a, *b, t)),
        _ => a.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::create;

    /// At its target a spring takes no time. Its loops must neither all run at once, which would never end, nor stop.
    #[test]
    fn an_endless_spring_at_its_target_goes_on() {
        let frozen = clock::Frozen::new();
        let o = create(
            "import QtQuick
            Item {
                id: root
                x: 100
                property int runs
                SequentialAnimation {
                    running: true; loops: Animation.Infinite
                    SmoothedAnimation { target: root; property: 'x'; to: 100; duration: 30; velocity: -1 }
                    ScriptAction { script: ++root.runs }
                }
            }",
        );
        for frame in 1..=5 {
            clock::tick(o.engine(), frozen.0 + Duration::from_millis(16 * frame));
        }
        assert_eq!(o.get_named("runs").unwrap().number(), 6.);
        o.destroy();
    }

    /// Loops are left out after a stall, not on a slow display or after a missed frame.
    #[test]
    fn scripts_run_for_every_loop_at_30_hz() {
        let frozen = clock::Frozen::new();
        let o = create(
            "import QtQuick
            Item {
                property int runs
                SequentialAnimation {
                    running: true; loops: Animation.Infinite
                    PauseAnimation { duration: 10 }
                    ScriptAction { script: ++runs }
                }
            }",
        );
        for ms in [33, 66, 99] {
            clock::tick(o.engine(), frozen.0 + Duration::from_millis(ms));
        }
        assert_eq!(o.get_named("runs").unwrap().number(), 9.);
        o.destroy();
    }

    /// A script that takes longer than its loop, as on a slow machine, must not make the next frame later still.
    #[test]
    fn slow_scripts_keep_their_distance() {
        let frozen = clock::Frozen::new();
        let o = create(
            "import QtQuick
            Item {
                property int runs
                SequentialAnimation {
                    running: true; loops: Animation.Infinite
                    PauseAnimation { duration: 50 }
                    ScriptAction { script: ++runs }
                }
            }",
        );
        let runs = || o.get_named("runs").unwrap().number() as u64;
        let mut at = 0;
        for _ in 0..100 {
            let before = runs();
            clock::tick(o.engine(), frozen.0 + Duration::from_millis(at));
            let took = 55 * (runs() - before);
            assert!(took <= 110, "{took}");
            at += took.max(16);
        }
    }
}

//! Sprite sheets use the image cache and the same frame clock as item animations.
use crate::{
    clock, image,
    item::{self, ITEM, Visual},
};
use dux_engine::{Engine, Native, Obj, Slot, Value, builtin::QT_OBJECT, class};
use dux_scene::{Affine, Cmd, Color, DisplayList, ImageCmd, Rect};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Instant;

class! {
    pub ANIMATED_SPRITE "AnimatedSprite": ITEM, mod a {
        state: |_|Rc::new(Player::default());
        props {
            RUN "running":Ty::Bool=>Def::Bool(true);
            INTERPOLATE "interpolate":Ty::Bool=>Def::Bool(true);
            SOURCE "source":Ty::Url;
            REVERSE "reverse":Ty::Bool;
            SYNC "frameSync":Ty::Bool;
            COUNT "frameCount":Ty::Int=>Def::Num(1.);
            H "frameHeight":Ty::Int;
            W "frameWidth":Ty::Int;
            X "frameX":Ty::Int;
            Y "frameY":Ty::Int;
            RATE "frameRate":Ty::Real,flag::RESET=>Def::Num(-2.);
            MS "frameDuration":Ty::Int,flag::RESET=>Def::Num(-2.);
            LOOPS "loops":Ty::Int=>Def::Num(-1.);
            PAUSED "paused":Ty::Bool;
            FRAME "currentFrame":Ty::Int;
            FINISH "finishBehavior":Ty::Enum("FinishBehavior");
        }
        signals { FINISHED "finished"; }
        methods {
            "start"=>|o,_|{if !o.flag(RUN){start(o)}Ok(Value::Undefined)};
            "restart"=>|o,_|{start(o);Ok(Value::Undefined)};
            "stop"=>|o,_|{o.set(RUN,false);Ok(Value::Undefined)};
            "pause"=>|o,_|{o.set(PAUSED,true);Ok(Value::Undefined)};
            "resume"=>|o,_|{o.set(PAUSED,false);Ok(Value::Undefined)};
            "advance"=>|o,args|{o.set(FRAME,o.num(FRAME)+args.first().map_or(1.,Value::number));Ok(Value::Undefined)};
        }
        enums {"LoopParameters"{Infinite=-1} "FinishBehavior"{FinishAtInitialFrame=0,FinishAtFinalFrame=1}}
    }
}
use a::*;
class! {
    pub SPRITE "Sprite": QT_OBJECT, mod s {
        state: |_|Rc::new(Entry);
        props {
            DURATION "duration":Ty::Int=>Def::Num(-1.);
            VAR "durationVariation":Ty::Int;
            RANDOM "randomStart":Ty::Bool;
            TO "to":Ty::Var;
            NAME "name":Ty::String;
            SOURCE "source":Ty::Url;
            REVERSE "reverse":Ty::Bool;
            SYNC "frameSync":Ty::Bool;
            FRAMES "frames":Ty::Int=>Def::Num(1.);
            COUNT "frameCount":Ty::Int=>Def::Num(1.);
            H "frameHeight":Ty::Int;
            W "frameWidth":Ty::Int;
            X "frameX":Ty::Int;
            Y "frameY":Ty::Int;
            RATE "frameRate":Ty::Real=>Def::Num(-2.);
            RATE_VAR "frameRateVariation":Ty::Real;
            MS "frameDuration":Ty::Int=>Def::Num(-2.);
            MS_VAR "frameDurationVariation":Ty::Int;
        }
        signals { ENTERED "entered"; }
        notify {
            "frameCountChanged" => "frames";
        }
    }
}
class! {
    pub SEQUENCE "SpriteSequence": ITEM,mod q {
        state: |_|Rc::new(Player::default());
        default: "sprites";
        props {
            RUN "running":Ty::Bool=>Def::Bool(true);
            INTERPOLATE "interpolate":Ty::Bool=>Def::Bool(true);
            GOAL "goalSprite":Ty::String;
            CURRENT "currentSprite":Ty::String,flag::READONLY;
            SPRITES "sprites":Ty::List("Sprite");
        }
        methods { "jumpTo"=>|o,a|{
            if let Some(name)=a.first(){player(o).jump(o,&name.text())}
            Ok(Value::Undefined)
        }; }
    }
}

struct Entry;
impl Native for Entry {
    fn changed(&self, o: &Obj, slot: Slot, _: &Value) {
        if slot == s::FRAMES {
            o.set(s::COUNT, o.num(slot))
        }
        if slot == s::COUNT {
            o.set(s::FRAMES, o.num(slot))
        }
        if let Some(parent) = o.parent().filter(|p| p.is_class(&SEQUENCE) && p.is_complete()) {
            player(&parent).sync(&parent);
        }
    }
}
fn start(o: &Obj) {
    player(o).loops.set(0);
    o.set(FRAME, 0);
    o.set(RUN, true);
    player(o).sync(o);
}
#[derive(Default)]
struct Player {
    sub: RefCell<Option<clock::Subscription>>,
    sheet: RefCell<Option<Obj>>,
    selected: Cell<usize>,
    frame: Cell<usize>,
    fraction: Cell<f64>,
    loops: Cell<usize>,
    last: Cell<Option<Instant>>,
    seed: Cell<u64>,
    variation: Cell<f64>,
}
fn player(o: &Obj) -> &Player {
    o.state().unwrap()
}
pub(crate) struct Sheet {
    count: usize,
    w: f64,
    h: f64,
    x: f64,
    y: f64,
    reverse: bool,
    sync: bool,
    pub(crate) ms: f64,
}
impl Sheet {
    pub(crate) fn new(o: &Obj, v: f64) -> Self {
        let single = o.is_class(&ANIMATED_SPRITE);
        let n = |one: Slot, many: Slot| o.num(if single { one } else { many });
        let vary = |slot| if single { 0. } else { v * o.num(slot) };
        let count = n(COUNT, s::COUNT).max(1.) as usize;
        let (rate, ms) = (n(RATE, s::RATE), n(MS, s::MS));
        let ms = if rate > 0. {
            1000. / (rate + vary(s::RATE_VAR))
        } else if ms > 0. {
            ms + vary(s::MS_VAR)
        } else if !single && o.num(s::DURATION) > 0. {
            // As in Qt, and despite its name, for one frame.
            o.num(s::DURATION) + vary(s::VAR)
        } else {
            1000. / count as f64
        };
        Self {
            count,
            w: n(W, s::W),
            h: n(H, s::H),
            x: n(X, s::X),
            y: n(Y, s::Y),
            reverse: o.flag(if single { REVERSE } else { s::REVERSE }),
            sync: o.flag(if single { SYNC } else { s::SYNC }),
            ms: ms.max(1.),
        }
    }
    pub(crate) fn rect(&self, width: f64, height: f64, frame: usize) -> Rect {
        let w = if self.w > 0. { self.w } else { (width - self.x) / self.count as f64 };
        let h = if self.h > 0. { self.h } else { height - self.y };
        let i = if self.reverse { self.count - 1 - frame % self.count } else { frame % self.count };
        let columns = ((width - self.x) / w).floor().max(1.) as usize;
        Rect::new(self.x + w * (i % columns) as f64, self.y + h * (i / columns) as f64, w, h)
    }
}
impl Player {
    fn random(&self) -> f64 {
        let seed = self.seed.get().wrapping_mul(6364136223846793005).wrapping_add(1);
        self.seed.set(seed);
        (seed >> 11) as f64 / (1u64 << 53) as f64
    }
    fn current(&self, o: &Obj) -> Option<Obj> {
        if o.is_class(&ANIMATED_SPRITE) {
            Some(o.clone())
        } else if let Value::List(l) = o.get(q::SPRITES) {
            l.get(self.selected.get())
        } else {
            None
        }
    }
    fn jump(&self, o: &Obj, name: &str) {
        if let Some(i) = o.objects(q::SPRITES).iter().position(|v| v.string(s::NAME).as_ref() == name) {
            self.selected.set(i);
            self.frame.set(0);
            self.sync(o)
        }
    }
    fn sync(&self, o: &Obj) {
        self.sub.take();
        self.fraction.set(0.);
        item::update(o);
        let Some(entry) = self.current(o) else { return };
        let single = o.is_class(&ANIMATED_SPRITE);
        let source = entry.string(if single { SOURCE } else { s::SOURCE });
        let spec = Sheet::new(&entry, self.variation.get());
        if single {
            self.frame.set(o.num(FRAME) as usize);
            item::set_implicit_size(o, spec.w, spec.h);
        }
        if source.is_empty() {
            if let Some(old) = self.sheet.take() {
                old.destroy()
            }
            return;
        }
        let url = image::resolve(&entry, &source);
        let old = self.sheet.borrow().clone();
        let sheet = if let Some(i) = old.filter(|i| i.string(image::image_base::SOURCE).as_ref() == url) {
            i
        } else {
            let i = Obj::of(o.engine(), &image::IMAGE);
            i.set_parent(Some(o));
            if let Some(old) = self.sheet.replace(Some(i.clone())) {
                old.destroy()
            }
            i.on(item::changed(image::image_base::STATUS), |i, _| {
                if i.num(image::image_base::STATUS) == 1.
                    && let Some(o) = i.parent()
                {
                    player(&o).sync(&o)
                }
            });
            i.set(image::image_base::SOURCE, Value::Url(url.into()));
            return;
        };
        let Some((width, height)) = image::texture(&sheet).and_then(|t| t.0.size()) else { return };
        let r = spec.rect(width.into(), height.into(), 0);
        item::set_implicit_size(o, r.w, r.h);
        if !single && o.string(q::CURRENT) != entry.string(s::NAME) {
            o.set(q::CURRENT, entry.get(s::NAME));
            if self.current(o).as_ref() != Some(&entry) {
                return;
            }
            entry.emit(s::ENTERED, &[]);
        }
        if !o.flag(RUN) || (single && o.flag(PAUSED)) || (!single && self.current(o).as_ref() != Some(&entry)) {
            return;
        }
        self.last.set(Some(clock::now(o.engine())));
        let weak = o.downgrade();
        let sub = clock::subscribe_seen(o.engine(), move |now| {
            if let Some(o) = weak.upgrade() {
                player(&o).step(&o, now, &spec)
            }
        });
        self.sub.replace(Some(sub));
    }
    fn step(&self, o: &Obj, now: Instant, spec: &Sheet) {
        let dt = now.saturating_duration_since(self.last.replace(Some(now)).unwrap_or(now)).as_secs_f64() * 1000.;
        let f = if spec.sync { 1. } else { self.fraction.get() + dt / spec.ms };
        self.fraction.set(f.fract());
        if o.flag(INTERPOLATE) {
            item::update(o)
        }
        if f < 1. {
            return;
        }
        let next = self.frame.get().saturating_add(f as usize);
        let i = next % spec.count;
        if o.is_class(&ANIMATED_SPRITE) {
            self.loops.set(self.loops.get().saturating_add(next / spec.count));
            if o.num(LOOPS) >= 0. && self.loops.get() as f64 >= o.num(LOOPS) {
                o.set(FRAME, if o.num(FINISH) == 1. { spec.count - 1 } else { 0 });
                o.set(RUN, false);
                o.emit(FINISHED, &[]);
            } else {
                o.set(FRAME, i)
            }
        } else if next >= spec.count {
            self.transition(o);
        } else {
            self.frame.set(i);
            item::update(o)
        }
    }
    fn transition(&self, o: &Obj) {
        let all = o.objects(q::SPRITES);
        let Some(current) = all.get(self.selected.get()) else { return };
        let goal = o.string(q::GOAL);
        let links = |entry: &Obj| {
            let Value::Js(to) = entry.get(s::TO) else { return Vec::new() };
            o.engine()
                .js()
                .entries(&to)
                .into_iter()
                .filter_map(|(name, v)| {
                    let i = all.iter().position(|a| a.string(s::NAME) == name)?;
                    Some((i, v.number().max(0.)))
                })
                .collect::<Vec<_>>()
        };
        let mut choices = links(current);
        if !goal.is_empty() {
            let mut queue = std::collections::VecDeque::from([(self.selected.get(), None)]);
            let mut seen = vec![false; all.len()];
            while let Some((i, first)) = queue.pop_front() {
                if seen[i] {
                    continue;
                }
                seen[i] = true;
                if all[i].string(s::NAME) == goal {
                    choices = vec![(first.unwrap_or(i), 1.)];
                    break;
                }
                for (j, _) in links(&all[i]) {
                    queue.push_back((j, first.or(Some(j))))
                }
            }
        }
        let mut sample = self.random() * choices.iter().map(|(_, v)| v).sum::<f64>();
        for (i, w) in choices {
            sample -= w;
            if sample < 0. {
                self.selected.set(i);
                break;
            }
        }
        let next = &all[self.selected.get()];
        self.variation.set(2. * self.random() - 1.);
        self.frame.set(if next.flag(s::RANDOM) { (next.num(s::COUNT) * self.random()) as usize } else { 0 });
        self.sync(o)
    }
}
impl Native for Player {
    fn begin(&self, o: &Obj) {
        item::set_visual(o, &Draw);
        self.seed.set(o.id())
    }
    fn complete(&self, o: &Obj) {
        self.sync(o)
    }
    fn leaving(&self, _: &Obj) {
        self.sub.take();
    }
    fn list_changed(&self, o: &Obj, slot: Slot) {
        if o.is_complete() && slot == q::SPRITES {
            self.selected.set(0);
            self.sync(o)
        }
    }
    fn changed(&self, o: &Obj, slot: Slot, _: &Value) {
        if !o.is_complete() || slot < RUN {
            return;
        }
        if o.is_class(&ANIMATED_SPRITE) {
            if slot == FRAME {
                self.frame.set(o.num(FRAME) as usize);
                item::update(o);
                return;
            }
            if slot == RUN && o.flag(RUN) {
                self.loops.set(0);
                o.set(FRAME, 0)
            }
        } else if matches!(slot, q::CURRENT | q::GOAL) {
            return;
        }
        self.sync(o)
    }
}
struct Draw;
impl Visual for Draw {
    fn paint(&self, o: &Obj, list: &mut DisplayList) {
        let state = player(o);
        let Some(entry) = state.current(o) else { return };
        let Some((source, sampling)) = state.sheet.borrow().as_ref().and_then(image::texture) else { return };
        let Some((width, height)) = source.size() else { return };
        let spec = Sheet::new(&entry, state.variation.get());
        for shift in 0..=1 {
            if shift == 1 {
                if !o.flag(INTERPOLATE) || state.fraction.get() == 0. || spec.count == 1 {
                    break;
                }
                list.cmds.push(Cmd::Save { transform: Affine::IDENTITY, opacity: state.fraction.get() as f32 })
            }
            let src = spec.rect(width.into(), height.into(), state.frame.get() + shift);
            list.cmds.push(Cmd::from(ImageCmd {
                source: source.clone(),
                sampling,
                src,
                dst: item::local_rect(o),
                tint: Color::WHITE,
                radii: [0.; 4],
            }));
            if shift == 1 {
                list.cmds.push(Cmd::Restore)
            }
        }
    }
}
pub fn register(e: &Engine) {
    e.register(
        "QtQuick",
        &[],
        &[("AnimatedSprite", &ANIMATED_SPRITE), ("Sprite", &SPRITE), ("SpriteSequence", &SEQUENCE)],
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::create;
    use std::time::Duration;
    fn loaded(o: &Obj) {
        let e = o.engine();
        let until = Instant::now() + Duration::from_secs(30);
        while !clock::active(e) {
            assert!(Instant::now() < until, "no picture");
            std::thread::sleep(Duration::from_millis(2));
            e.poll();
        }
    }
    const URL: &str =
        concat!("file://", env!("CARGO_MANIFEST_DIR"), "/../../tests/conformance/sprites/frames/colors.png");
    #[test]
    fn sheet_and_finish() {
        let frozen = clock::Frozen::new();
        let o = create(
            "import QtQuick\nAnimatedSprite { frameCount: 3; frameWidth: 2; frameHeight: 4; frameSync: true; loops: 1; reverse: true }",
        );
        o.set(SOURCE, Value::Url(URL.into()));
        loaded(&o);
        let mut list = DisplayList::default();
        Draw.paint(&o, &mut list);
        let Cmd::Image(i) = &list.cmds[0] else { panic!() };
        assert_eq!(i.src, Rect::new(4., 0., 2., 4.));
        let now = frozen.0;
        for index in 1..=3 {
            clock::tick(o.engine(), now + Duration::from_millis(index * 16));
            assert_eq!(o.num(FRAME), (index % 3) as f64)
        }
        assert!(!o.flag(RUN));
        assert!(!clock::active(o.engine()));
    }
    #[test]
    fn only_what_is_set_varies() {
        let all = [
            ("", 200.),
            ("duration: 300", 300.),
            ("duration: 300; durationVariation: 200", 400.),
            ("duration: 300; frameDurationVariation: 900; frameRateVariation: 100", 300.),
            ("frameDuration: 100; frameRateVariation: 5; durationVariation: 70", 100.),
            ("frameDuration: 100; frameDurationVariation: 50", 125.),
            ("frameRate: 10; frameRateVariation: 20; frameDurationVariation: 900", 50.),
            ("frameRate: 10; frameRateVariation: -40", 1.),
        ];
        for (set, ms) in all {
            let o = create(format!("import QtQuick\nSprite {{ frameCount: 5; {set} }}"));
            assert_eq!(Sheet::new(&o, 0.5).ms, ms, "{set}");
        }
        assert_eq!(Sheet::new(&create("import QtQuick\nAnimatedSprite { frameCount: 5 }"), 0.).ms, 200.);
    }
    #[test]
    fn sequence_follows_goal() {
        let frozen = clock::Frozen::new();
        let o = create(
            "import QtQuick\nSpriteSequence {goalSprite:'end'; Sprite{name:'start'; frameSync:true; to: ({middle:1})} Sprite{name:'middle'; frameSync:true; to: ({end:1})} Sprite{name:'end';frameSync:true} }",
        );
        for entry in o.objects(q::SPRITES) {
            entry.set(s::SOURCE, Value::Url(URL.into()))
        }
        player(&o).sync(&o);
        loaded(&o);
        let now = frozen.0;
        assert_eq!(&*o.string(q::CURRENT), "start");
        clock::tick(o.engine(), now + Duration::from_millis(16));
        assert_eq!(&*o.string(q::CURRENT), "middle");
        clock::tick(o.engine(), now + Duration::from_millis(32));
        assert_eq!(&*o.string(q::CURRENT), "end");
    }
}

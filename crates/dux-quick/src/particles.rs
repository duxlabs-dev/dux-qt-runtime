//! One simulation per ParticleSystem. The clock moves particles in system space,
//! while painters convert them to their own local coordinates.
mod affect;
mod data;
mod paint;
mod sample;
use crate::{
    clock, image,
    item::{self, ITEM, Visual, item as base},
    shader::SHADER,
};
use dux_engine::{Engine, Native, Obj, Slot, Value, WeakObj, builtin::QT_OBJECT, class};
use dux_scene::{Affine, Color, Point, Rect};
use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    rc::Rc,
    time::Instant,
};

class! {
    pub SYSTEM "ParticleSystem": ITEM, mod sys {
        state: |_| Rc::new(System::default());
        props {
            RUN "running":Ty::Bool=>Def::Bool(true);
            PAUSED "paused":Ty::Bool;
            EMPTY "empty":Ty::Bool,flag::READONLY=>Def::Bool(true);
        }
        signals { INIT "systemInitialized"; }
        methods {
            "pause"=>|o,_|{o.set(sys::PAUSED,true);Ok(Value::Undefined)};
            "resume"=>|o,_|{o.set(sys::PAUSED,false);Ok(Value::Undefined)};
            "start"=>|o,_|{start(o,true);Ok(Value::Undefined)};
            "stop"=>|o,_|{start(o,false);Ok(Value::Undefined)};
            "reset"=>|o,_|{system(o).reset(o);Ok(Value::Undefined)};
            "restart"=>|o,_|{system(o).reset(o);start(o,true);Ok(Value::Undefined)};
            "duration"=>|_,_|Ok((-1).into());
        }
    }
}
class! {
    pub EMITTER "Emitter":ITEM, mod emit {
        state: |_|Rc::new(Node::default());
        props {
            SYSTEM "system":Ty::Object("ParticleSystem");
            GROUP "group":Ty::String;
            SHAPE "shape":Ty::Object("ParticleExtruder");
            START "startTime":Ty::Int;
            RATE "emitRate":Ty::Real=>Def::Num(10.);
            LIFE "lifeSpan":Ty::Int=>Def::Num(1000.);
            LIFE_VAR "lifeSpanVariation":Ty::Int;
            MAX "maximumEmitted":Ty::Int=>Def::Num(-1.);
            SIZE "size":Ty::Real=>Def::Num(16.);
            END "endSize":Ty::Real=>Def::Num(-1.);
            SIZE_VAR "sizeVariation":Ty::Real;
            V "velocity":Ty::Object("NullVector");
            A "acceleration":Ty::Object("NullVector");
            MOVEMENT "velocityFromMovement":Ty::Real;
        }
        signals { EMIT "emitParticles"("particles"); }
        notify {
            "extruderChanged" => "shape";
            "particleDurationChanged" => "lifeSpan";
            "particleDurationVariationChanged" => "lifeSpanVariation";
            "particleSizeChanged" => "size";
            "particleEndSizeChanged" => "endSize";
            "particleSizeVariationChanged" => "sizeVariation";
            "particlesPerSecondChanged" => "emitRate";
        }
        methods {
            "burst"=>|o,a|{
                let count=a.first().map_or(0,|v|v.number() as usize);
                let at=(a.len()>=3).then(||Point::new(a[1].number(),a[2].number()));
                node(o).bursts.borrow_mut().push((count,at));wake(o);
                Ok(Value::Undefined)
            };
            "pulse"=>|o,a|{node(o).pulse.set(a.first().map_or(0.,|v|v.number()*0.001));wake(o);Ok(Value::Undefined)};
            "reset"=>|o,_|{node(o).reset();Ok(Value::Undefined)};
        }
        enums {"Lifetime"{InfiniteLife=600000}}
    }
}
class! {
    pub TRAIL "TrailEmitter":EMITTER,mod trail {
        props {
            FOLLOW "follow":Ty::String;
            RATE "emitRatePerParticle":Ty::Int;
            SHAPE "emitShape":Ty::Object("ParticleExtruder");
            H "emitHeight":Ty::Real;
            W "emitWidth":Ty::Real;
        }
        signals { FOLLOWED "emitFollowParticles"("particles","followed"); }
        notify {
            "emissionShapeChanged" => "emitShape";
            "emitterXVariationChanged" => "emitWidth";
            "emitterYVariationChanged" => "emitHeight";
            "particlesPerParticlePerSecondChanged" => "emitRatePerParticle";
        }
        enums {"EmitSize"{ParticleSize=-2}}
    }
}
// Burst-only configurations can use Emitter.burst() or this zero-rate variant.
class! { pub BURST "BurstEmitter":EMITTER,mod burst {
    props { COUNT "count":Ty::Int=>Def::Num(1.); }
}}
class! {
    pub GROUP "ParticleGroup":QT_OBJECT,mod group{
        state: |_|Rc::new(Node::default());
        default:"particleChildren";
        props {
            DURATION "duration":Ty::Int=>Def::Num(-1.);
            VAR "durationVariation":Ty::Int;
            RANDOM "randomStart":Ty::Bool;
            TO "to":Ty::Var;
            NAME "name":Ty::String;
            SYSTEM "system":Ty::Object("ParticleSystem");
            CHILDREN "particleChildren":Ty::List("");
        }
        signals{ ENTERED "entered"; }
    }
}
class! { pub DIRECTION "NullVector":QT_OBJECT,mod direction{ kind: Kind::Abstract(""); } }
class! { pub POINT "PointDirection":DIRECTION,mod point{
    props { X "x":Ty::Real; Y "y":Ty::Real; DX "xVariation":Ty::Real; DY "yVariation":Ty::Real; }
}}
class! { pub ANGLE "AngleDirection":DIRECTION,mod angle{
    props { A "angle":Ty::Real; M "magnitude":Ty::Real; DA "angleVariation":Ty::Real; DM "magnitudeVariation":Ty::Real; }
}}
class! { pub TARGET "TargetDirection":DIRECTION,mod target{
    props {
        X "targetX":Ty::Real; Y "targetY":Ty::Real; ITEM "targetItem":Ty::Object("Item");
        VAR "targetVariation":Ty::Real; PROP "proportionalMagnitude":Ty::Bool;
        M "magnitude":Ty::Real; DM "magnitudeVariation":Ty::Real;
    }
        notify {
            "proprotionalMagnitudeChanged" => "proportionalMagnitude";
        }
    }
}
class! { pub SUM "CumulativeDirection":DIRECTION,mod sum{
    default:"directions";
    props { LIST "directions":Ty::List("NullVector"); }
}}
class! { pub SHAPE "ParticleExtruder":QT_OBJECT,mod shape{ kind: Kind::Abstract(""); } }
class! { pub RECT "RectangleShape":SHAPE,mod rectangle{props { FILL "fill":Ty::Bool=>Def::Bool(true); }} }
class! { pub ELLIPSE "EllipseShape":SHAPE,mod ellipse{props { FILL "fill":Ty::Bool=>Def::Bool(true); }} }
class! { pub LINE "LineShape":SHAPE,mod line{props { MIRROR "mirrored":Ty::Bool; }} }
class! { pub MASK "MaskShape":SHAPE,mod mask{
    state: |_|Rc::new(sample::Mask::default());
    props { SOURCE "source":Ty::Url; }
}}
class! { pub AFFECTOR "ParticleAffector":ITEM,mod aff{
    kind: Kind::Abstract("");
    state: |_|Rc::new(Node::default());
    props {
        SYSTEM "system":Ty::Object("ParticleSystem");
        GROUPS "groups":Ty::Array;
        COLLIDE "whenCollidingWith":Ty::Array;
        ONCE "once":Ty::Bool;
        SHAPE "shape":Ty::Object("ParticleExtruder");
    }
    signals { AFFECTED "affected"("x","y"); }
}}
class! { pub CUSTOM "Affector":AFFECTOR,mod custom{
    props {
        REL "relative":Ty::Bool=>Def::Bool(true);
        P "position":Ty::Object("NullVector"); V "velocity":Ty::Object("NullVector"); A "acceleration":Ty::Object("NullVector");
    }
    signals { APPLY "affectParticles"("particles","dt"); }
}}
class! { pub AGE "Age":AFFECTOR,mod age{
    props { LEFT "lifeLeft":Ty::Int; ADVANCE "advancePosition":Ty::Bool=>Def::Bool(true); }
}}
class! { pub FRICTION "Friction":AFFECTOR,mod friction{
    props { FACTOR "factor":Ty::Real; THRESHOLD "threshold":Ty::Real; }
}}
class! { pub GRAVITY "Gravity":AFFECTOR,mod gravity{
    props { MAG "magnitude":Ty::Real=>Def::Num(-10.); ACCEL "acceleration":Ty::Real=>Def::Num(-10.); ANGLE "angle":Ty::Real=>Def::Num(90.); }
}}
class! { pub WANDER "Wander":AFFECTOR,mod wander{
    props { PACE "pace":Ty::Real; X "xVariance":Ty::Real; Y "yVariance":Ty::Real; MODE "affectedParameter":Ty::Enum("AffectableParameters")=>Def::Num(1.); }
    enums {"AffectableParameters"{Position=0,Velocity=1,Acceleration=2}}
}}
class! { pub ATTRACTOR "Attractor":AFFECTOR,mod attract{
    props {
        STRENGTH "strength":Ty::Real; X "pointX":Ty::Real; Y "pointY":Ty::Real;
        MODE "affectedParameter":Ty::Enum("AffectableParameters")=>Def::Num(1.);
        DIST "proportionalToDistance":Ty::Enum("Proportion")=>Def::Num(1.);
    }
    enums {
        "AffectableParameters"{Position=0,Velocity=1,Acceleration=2}
        "Proportion"{Constant=0,Linear=1,Quadratic=2,InverseLinear=3,InverseQuadratic=4}
    }
}}
class! { pub TURBULENCE "Turbulence":AFFECTOR,mod turb{
    props { STRENGTH "strength":Ty::Real=>Def::Num(10.); SOURCE "noiseSource":Ty::Url; }
}}
class! { pub GOAL "GroupGoal":AFFECTOR,mod goal{
    props { NAME "goalState":Ty::String; JUMP "jump":Ty::Bool; }
}}
class! { pub SPRITE_GOAL "SpriteGoal":AFFECTOR,mod sprite_goal{
    props { NAME "goalState":Ty::String; JUMP "jump":Ty::Bool; SYSTEM_STATES "systemStates":Ty::Bool; }
}}
class! { pub PAINTER "ParticlePainter":ITEM,mod painter{
    kind: Kind::Abstract("");
    state: |_| Rc::new(Node::default());
    props { SYSTEM "system":Ty::Object("ParticleSystem"); GROUPS "groups":Ty::Array; }
}}
class! { pub IMAGE "ImageParticle":PAINTER,mod img{
    props {
        SOURCE "source":Ty::Url; SPRITES "sprites":Ty::List("Sprite");
        STATUS "status":Ty::Enum("Status"),flag::READONLY;
        COLORS "colorTable":Ty::Url; SIZES "sizeTable":Ty::Url; OPACITIES "opacityTable":Ty::Url;
        COLOR "color":Ty::Color,flag::ALWAYS; VAR "colorVariation":Ty::Real;
        R "redVariation":Ty::Real; G "greenVariation":Ty::Real; B "blueVariation":Ty::Real;
        ALPHA "alpha":Ty::Real=>Def::Num(1.); DA "alphaVariation":Ty::Real;
        ROT "rotation":Ty::Real; DR "rotationVariation":Ty::Real;
        SPEED "rotationVelocity":Ty::Real; DS "rotationVelocityVariation":Ty::Real;
        AUTO "autoRotation":Ty::Bool; X "xVector":Ty::Object("NullVector"); Y "yVector":Ty::Object("NullVector");
        INTERPOLATE "spritesInterpolate":Ty::Bool=>Def::Bool(true);
        EFFECT "entryEffect":Ty::Enum("EntryEffect")=>Def::Num(1.);
    }
        notify {
            "imageChanged" => "source";
            "colortableChanged" => "colorTable";
            "sizetableChanged" => "sizeTable";
            "opacitytableChanged" => "opacityTable";
        }
    enums { "Status"{Null=0,Ready=1,Loading=2,Error=3} "EntryEffect"{None=0,Fade=1,Scale=2} }
}}
class! { pub ITEMS "ItemParticle":PAINTER,mod items {
    attached: ATTACHED;
    props { FADE "fade":Ty::Bool=>Def::Bool(true); DELEGATE "delegate":Ty::Component; }
    methods{
        "freeze"=>|o,a|paint::control(o,a,0);
        "unfreeze"=>|o,a|paint::control(o,a,1);
        "take"=>|o,a|paint::control(o,a,2);
        "give"=>|o,a|paint::control(o,a,3);
    }
}}
class! { ATTACHED "ItemParticleAttached":QT_OBJECT,mod attached{
    props { PARTICLE "particle":Ty::Object("ItemParticle"),flag::READONLY; }
    signals { ATTACHED "attached"; DETACHED "detached"; }
}}
class! { pub SHADER_PARTICLE "CustomParticle":SHADER,mod shader_particle {
    state: |_|Rc::new(Node::default());
    props { SYSTEM "system":Ty::Object("ParticleSystem"); GROUPS "groups":Ty::Array; }
}}
pub fn register(e: &Engine) {
    e.register(
        "QtQuick.Particles",
        &["QtQuick"],
        &[
            ("ParticleSystem", &SYSTEM),
            ("Emitter", &EMITTER),
            ("TrailEmitter", &TRAIL),
            ("BurstEmitter", &BURST),
            ("ParticleGroup", &GROUP),
            ("NullVector", &DIRECTION),
            ("PointDirection", &POINT),
            ("AngleDirection", &ANGLE),
            ("TargetDirection", &TARGET),
            ("CumulativeDirection", &SUM),
            ("ParticleExtruder", &SHAPE),
            ("RectangleShape", &RECT),
            ("EllipseShape", &ELLIPSE),
            ("LineShape", &LINE),
            ("MaskShape", &MASK),
            ("ParticleAffector", &AFFECTOR),
            ("Affector", &CUSTOM),
            ("Age", &AGE),
            ("Friction", &FRICTION),
            ("Gravity", &GRAVITY),
            ("Wander", &WANDER),
            ("Attractor", &ATTRACTOR),
            ("Turbulence", &TURBULENCE),
            ("GroupGoal", &GOAL),
            ("SpriteGoal", &SPRITE_GOAL),
            ("ParticlePainter", &PAINTER),
            ("ImageParticle", &IMAGE),
            ("ItemParticle", &ITEMS),
            ("CustomParticle", &SHADER_PARTICLE),
        ],
    );
}

#[derive(Default)]
struct Node {
    system: RefCell<WeakObj>,
    bursts: RefCell<Vec<(usize, Option<Point>)>>,
    pulse: Cell<f64>,
    fraction: Cell<f64>,
    previous: Cell<Option<Point>>,
    following: RefCell<HashMap<u64, f64>>,
    seen: RefCell<HashSet<u64>>,
    resources: paint::Resources,
}
fn node(o: &Obj) -> &Node {
    o.state().unwrap()
}
fn system(o: &Obj) -> &System {
    o.state().unwrap()
}
fn slot(o: &Obj) -> Slot {
    if o.is_class(&GROUP) {
        group::SYSTEM
    } else if o.is_class(&SHADER_PARTICLE) {
        shader_particle::SYSTEM
    } else if o.is_class(&AFFECTOR) {
        aff::SYSTEM
    } else if o.is_class(&EMITTER) {
        emit::SYSTEM
    } else {
        painter::SYSTEM
    }
}
fn wake(o: &Obj) {
    let target = node(o).system.borrow().upgrade();
    if let Some(s) = target {
        system(&s).schedule(&s)
    }
}
fn start(o: &Obj, on: bool) {
    o.set(sys::RUN, on);
    o.set(sys::PAUSED, false);
}
fn groups(o: &Obj) -> Vec<Rc<str>> {
    let id = if o.is_class(&SHADER_PARTICLE) { shader_particle::GROUPS } else { painter::GROUPS };
    strings(o, id)
}
fn strings(o: &Obj, id: Slot) -> Vec<Rc<str>> {
    if let Value::Array(a) = o.get(id) { a.iter().map(Value::text).collect() } else { vec![] }
}
impl Node {
    fn detach(&self, o: &Obj) {
        if let Some(old) = self.system.take().upgrade() {
            let s = system(&old);
            s.nodes.borrow_mut().retain(|w| !w.is(o));
            s.schedule(&old)
        }
    }
    fn attach(&self, o: &Obj) {
        self.detach(o);
        let Some(target) = o.obj(slot(o)).filter(|t| t.is_class(&SYSTEM)) else { return };
        self.system.replace(target.downgrade());
        let s = system(&target);
        s.nodes.borrow_mut().push(o.downgrade());
        s.schedule(&target)
    }
    fn reset(&self) {
        self.bursts.take();
        self.pulse.set(0.);
        self.previous.take();
        self.fraction.set(0.);
        self.seen.borrow_mut().clear();
        self.following.borrow_mut().clear();
    }
}
impl Native for Node {
    fn begin(&self, o: &Obj) {
        if o.is_class(&EMITTER) {
            for id in [emit::V, emit::A] {
                set_default(o, id, &DIRECTION)
            }
            if o.is_class(&BURST) {
                o.set_quiet(emit::RATE, 0.)
            }
        }
        if o.is_class(&AFFECTOR) {
            set_default(o, aff::SHAPE, &RECT);
            if o.is_class(&CUSTOM) {
                for id in [custom::P, custom::V, custom::A] {
                    set_default(o, id, &DIRECTION)
                }
            }
        }
        if o.is_class(&PAINTER) || o.is_class(&SHADER_PARTICLE) {
            o.set_quiet(slot(o) + 1, Value::from(vec![Value::str("")]));
            item::set_visual(o, &paint::Draw);
        }
    }
    fn complete(&self, o: &Obj) {
        let s = slot(o);
        if o.obj(s).is_none() {
            let parent = o.parent().or_else(|| o.is_class(&ITEM).then(|| item::parent_item(o)).flatten());
            if let Some(p) = parent.filter(|p| p.is_class(&SYSTEM)) {
                o.set(s, p)
            }
        }
        self.attach(o);
        if o.is_class(&GROUP) {
            self.redirect(o)
        }
        if o.is_class(&BURST) && o.flag(base::ENABLED) {
            self.bursts.borrow_mut().push((o.num(burst::COUNT) as usize, None));
            wake(o)
        }
        if o.is_class(&IMAGE) || o.is_class(&TURBULENCE) {
            self.resources.load(o)
        }
    }
    fn changed(&self, o: &Obj, s: Slot, _: &Value) {
        if o.is_class(&GRAVITY) {
            if s == gravity::ACCEL {
                o.warn("The acceleration property is deprecated. Please use magnitude instead.");
                o.set(gravity::MAG, o.num(s));
            } else if s == gravity::MAG {
                o.set_quiet(gravity::ACCEL, o.num(s));
                o.announce(gravity::ACCEL);
            }
        }
        if o.is_class(&IMAGE) && s == img::COLOR {
            self.resources.colored.set(true)
        }
        if !o.is_complete() {
            return;
        }
        if s == slot(o) {
            self.attach(o)
        }
        if o.is_class(&GROUP) && matches!(s, group::SYSTEM | group::NAME) {
            self.redirect(o)
        }
        if o.is_class(&EMITTER) && matches!(s, base::ENABLED | emit::RATE | emit::MAX) {
            wake(o)
        }
        if o.is_class(&IMAGE) && matches!(s, img::SOURCE | img::COLORS | img::SIZES | img::OPACITIES)
            || o.is_class(&TURBULENCE) && s == turb::SOURCE
        {
            self.resources.load(o)
        }
        if o.is_class(&PAINTER) {
            item::update(o)
        }
    }
    fn list_changed(&self, o: &Obj, s: Slot) {
        if o.is_complete() && o.is_class(&IMAGE) && s == img::SPRITES {
            self.resources.load(o)
        }
        if o.is_complete() && o.is_class(&GROUP) && s == group::CHILDREN {
            self.redirect(o)
        }
    }
    fn leaving(&self, o: &Obj) {
        self.detach(o);
        self.resources.clear()
    }
}
fn set_default(o: &Obj, id: Slot, c: &'static dux_engine::Class) {
    let d = Obj::of(o.engine(), c);
    d.set_parent(Some(o));
    o.set_quiet(id, d)
}
impl Node {
    fn redirect(&self, o: &Obj) {
        let Value::List(children) = o.get(group::CHILDREN) else { return };
        for c in children.to_vec() {
            if c.state::<Node>().is_none() {
                continue;
            }
            let s = slot(&c);
            c.set(s, o.get(group::SYSTEM));
            let name = o.get(group::NAME);
            if c.is_class(&TRAIL) {
                c.set(trail::FOLLOW, name)
            } else if c.is_class(&EMITTER) {
                c.set(emit::GROUP, name)
            } else if !c.is_class(&GROUP) {
                c.set(s + 1, Value::from(vec![name]))
            }
        }
    }
}
#[derive(Default)]
struct System {
    sub: RefCell<Option<clock::Subscription>>,
    last: Cell<Option<Instant>>,
    time: Cell<f64>,
    generation: Cell<u64>,
    nodes: RefCell<Vec<WeakObj>>,
    particles: RefCell<Vec<Particle>>,
    random: sample::Random,
}
impl Native for System {
    fn complete(&self, o: &Obj) {
        self.random.seed(o.id());
        self.schedule(o);
        o.emit(sys::INIT, &[])
    }
    fn changed(&self, o: &Obj, s: Slot, _: &Value) {
        if o.is_complete() && matches!(s, sys::RUN | sys::PAUSED) {
            if !o.flag(sys::RUN) && s == sys::RUN {
                self.reset(o)
            }
            self.schedule(o)
        }
    }
    fn leaving(&self, _: &Obj) {
        self.sub.take();
    }
}
#[derive(Default)]
struct Particle {
    id: u64,
    emitter: u64,
    group: Rc<str>,
    sprite: Rc<str>,
    goal: Rc<str>,
    born: f64,
    age: f64,
    life: f64,
    group_time: f64,
    p: Point,
    v: Point,
    a: Point,
    size: f64,
    end: f64,
    rotation: f64,
    speed: f64,
    auto: bool,
    color: Color,
    basis: [Point; 2],
    frame: [f64; 5],
    seed: f64,
}
impl Particle {
    fn fraction(&self) -> f64 {
        (self.age / self.life.max(1e-8)).clamp(0., 1.)
    }
    fn size(&self) -> f64 {
        self.size + (self.end - self.size) * self.fraction()
    }
    fn move_by(&mut self, dt: f64) {
        self.p.x += (self.v.x + self.a.x * dt * 0.5) * dt;
        self.p.y += (self.v.y + self.a.y * dt * 0.5) * dt;
        self.v.x += self.a.x * dt;
        self.v.y += self.a.y * dt;
    }
}
fn origin(o: &Obj, s: &Obj) -> Point {
    item::map(o, Some(s)).unwrap_or_default().map(Point::default())
}
impl System {
    fn parts(&self) -> Vec<Obj> {
        self.nodes.borrow().iter().filter_map(WeakObj::upgrade).collect()
    }
    fn reset(&self, o: &Obj) {
        self.generation.set(self.generation.get() + 1);
        self.time.set(0.);
        self.last.set(None);
        self.particles.borrow_mut().clear();
        for n in self.parts() {
            node(&n).reset();
            if n.is_class(&ITEMS) {
                node(&n).resources.clear()
            }
            if n.is_class(&PAINTER) || n.is_class(&SHADER_PARTICLE) {
                item::update(&n)
            }
        }
        o.set(sys::EMPTY, true);
        self.schedule(o)
    }
    fn schedule(&self, o: &Obj) {
        let needed = o.is_complete()
            && o.flag(sys::RUN)
            && !o.flag(sys::PAUSED)
            && (!self.particles.borrow().is_empty()
                || self.nodes.borrow().iter().filter_map(WeakObj::upgrade).any(|n| {
                    n.is_class(&EMITTER)
                        && (!node(&n).bursts.borrow().is_empty()
                            || node(&n).pulse.get() > 0.
                            || (!n.is_class(&TRAIL)
                                && n.flag(base::ENABLED)
                                && n.num(emit::RATE) > 0.
                                && n.num(emit::MAX) != 0.))
                }));
        if !needed {
            self.sub.take();
            self.last.set(None);
        } else if self.sub.borrow().is_none() {
            self.last.set(Some(clock::now(o.engine())));
            let weak = o.downgrade();
            self.sub.replace(Some(clock::subscribe_seen(o.engine(), move |now| {
                if let Some(o) = weak.upgrade() {
                    system(&o).step(&o, now)
                }
            })));
        }
    }
    fn step(&self, o: &Obj, now: Instant) {
        let dt = self.last.replace(Some(now)).map_or(0., |last| now.saturating_duration_since(last).as_secs_f64());
        self.time.set(self.time.get() + dt);
        let epoch = self.generation.get();
        let nodes = self.parts();
        // Scripts may reset the system or change its children mid-tick.
        let mut particles = self.particles.take();
        for p in &mut particles {
            if nodes.iter().any(|n| n.is_class(&ITEMS) && node(n).resources.frozen(p.id)) {
                continue;
            }
            p.age += dt;
            p.move_by(dt);
        }
        particles.retain(|p| p.life > 0. && p.age < p.life);
        for trail in [false, true] {
            for n in nodes.iter().filter(|n| n.is_class(&EMITTER) && n.is_class(&TRAIL) == trail) {
                self.emit(o, n, dt, &mut particles);
                if epoch != self.generation.get() {
                    return;
                }
            }
        }
        affect::apply(self, o, &nodes, dt, &mut particles);
        if epoch != self.generation.get() {
            return;
        }
        particles.retain(|p| p.life > 0. && p.age < p.life);
        let empty = particles.is_empty();
        for painter in nodes.iter().filter(|n| n.is_class(&PAINTER) || n.is_class(&SHADER_PARTICLE)) {
            if painter.is_class(&ITEMS) {
                node(painter).resources.delegates(o, painter, &particles)
            }
            item::update(painter)
        }
        if epoch != self.generation.get() {
            return;
        }
        self.particles.replace(particles);
        o.set(sys::EMPTY, empty);
        self.schedule(o)
    }
    fn emit(&self, sys: &Obj, o: &Obj, dt: f64, particles: &mut Vec<Particle>) {
        let n = node(o);
        let at = origin(o, sys);
        let prev = n.previous.replace(Some(at));
        let last = prev.unwrap_or(at);
        let movement = o.num(emit::MOVEMENT) / dt.max(1e-9);
        let extra = Point::new((at.x - last.x) * movement, (at.y - last.y) * movement);
        let max = o.num(emit::MAX);
        let mut space = if max < 0. {
            usize::MAX
        } else {
            (max as usize).saturating_sub(particles.iter().filter(|p| p.emitter == o.id()).count())
        };
        let group = o.string(emit::GROUP);
        let velocity = o.obj(emit::V);
        let acceleration = o.obj(emit::A);
        let life = o.num(emit::LIFE);
        let variation = o.num(emit::LIFE_VAR);
        let size = o.num(emit::SIZE);
        let end = o.num(emit::END);
        let size_var = o.num(emit::SIZE_VAR);
        let rng = &self.random;
        let mut spawn =
            |particles: &mut Vec<Particle>, count: usize, base: Point, r: Rect, shape: Option<&Obj>, spread: f64| {
                let count = count.min(space).min(1_000_000);
                space -= count;
                for i in 0..count {
                    let age = spread * (count - 1 - i) as f64 / count as f64;
                    let life = (life + rng.vary(variation)) * 0.001;
                    if life <= age {
                        continue;
                    }
                    let delta = rng.shape(shape, r);
                    let mut p = Point::new(base.x + delta.x, base.y + delta.y);
                    if spread > 0. {
                        p.x -= (at.x - last.x) * age / dt.max(1e-9);
                        p.y -= (at.y - last.y) * age / dt.max(1e-9)
                    }
                    let mut v = rng.direction(velocity.as_ref(), p, sys);
                    v.x += extra.x;
                    v.y += extra.y;
                    let a = rng.direction(acceleration.as_ref(), p, sys);
                    let d = rng.vary(size_var);
                    let mut data = Particle {
                        id: o.engine().next_id(),
                        group: group.clone(),
                        emitter: o.id(),
                        age,
                        life,
                        born: self.time.get() - age,
                        p,
                        v,
                        a,
                        size: (size + d).max(0.),
                        end: ((if end < 0. { size } else { end }) + d).max(0.),
                        color: Color::WHITE,
                        basis: [Point::new(1., 0.), Point::new(0., 1.)],
                        seed: rng.unit(),
                        ..Default::default()
                    };
                    data.move_by(age);
                    particles.push(data)
                }
            };
        let begin = particles.len();
        let shape = o.obj(emit::SHAPE);
        let bounds = item::local_rect(o);
        for (count, pos) in n.bursts.take() {
            spawn(particles, count, pos.unwrap_or(at), bounds, shape.as_ref(), 0.)
        }
        let pulse = n.pulse.get();
        n.pulse.set((pulse - dt).max(0.));
        let duration = if o.flag(base::ENABLED) {
            dt + if prev.is_none() { o.num(emit::START) * 0.001 } else { 0. }
        } else {
            pulse.min(dt)
        };
        if o.is_class(&TRAIL) {
            let follow = o.string(trail::FOLLOW);
            let shape = o.obj(trail::SHAPE);
            let rate = o.num(trail::RATE);
            let mut active = HashMap::new();
            for i in 0..begin {
                let p = &particles[i];
                if p.group != follow {
                    continue;
                }
                let f = n.following.borrow().get(&p.id).copied().unwrap_or_default() + duration * rate;
                active.insert(p.id, f.fract());
                if f < 1. {
                    continue;
                }
                let dim = |id| if o.num(id) == -2. { p.size() } else { o.num(id) };
                let (w, h) = (dim(trail::W), dim(trail::H));
                let start = particles.len();
                spawn(particles, f as usize, p.p, Rect::new(-w / 2., -h / 2., w, h), shape.as_ref(), duration);
                if o.is_listened(trail::FOLLOWED) {
                    let (parents, kids) = particles.split_at_mut(start);
                    data::signal(o, trail::FOLLOWED, kids, Some(&mut parents[i]), None);
                }
            }
            n.following.replace(active);
        } else {
            let f = n.fraction.get() + duration * o.num(emit::RATE).max(0.);
            n.fraction.set(f.fract());
            spawn(particles, f as usize, at, bounds, shape.as_ref(), duration);
        }
        if particles.len() > begin && o.is_listened(emit::EMIT) {
            data::signal(o, emit::EMIT, &mut particles[begin..], None, None)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::create;
    use dux_scene::{Cmd, DisplayList};
    use std::time::Duration;

    #[test]
    fn gravity_expiry_and_idle() {
        let frozen = clock::Frozen::new();
        let o = create(
            r#"import QtQuick
import QtQuick.Particles
ParticleSystem {
    Emitter { id: emitter; enabled: false; lifeSpan: 500; velocity: PointDirection { x: 30 } }
    Gravity { magnitude: 100; angle: 90 }
    Component.onCompleted: emitter.burst(3,10,20)
}"#,
        );
        let now = frozen.0;
        clock::tick(o.engine(), now);
        clock::tick(o.engine(), now + Duration::from_millis(100));
        {
            let ps = system(&o).particles.borrow();
            assert_eq!(ps.len(), 3);
            assert!((ps[0].p.x - 13.).abs() < 1e-6);
            assert!((ps[0].v.y - 10.).abs() < 0.5);
        }
        clock::tick(o.engine(), now + Duration::from_millis(501));
        assert!(o.flag(sys::EMPTY));
        assert!(!clock::active(o.engine()));
        o.destroy()
    }
    #[test]
    fn image_painter_draws_burst_and_clears_on_reset() {
        let frozen = clock::Frozen::new();
        let o = create(concat!(
            "import QtQuick\nimport QtQuick.Particles\nParticleSystem { BurstEmitter { count: 2; size: 12 } ImageParticle { entryEffect:ImageParticle.None; color:'red'; source:'file://",
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/conformance/quick/visual_image/sample.png' } }"
        ));
        let img = system(&o).parts().into_iter().find(|p| p.is_class(&IMAGE)).unwrap();
        while img.num(img::STATUS) as i32 != 1 {
            o.engine().poll();
            std::thread::sleep(Duration::from_millis(2))
        }
        clock::tick(o.engine(), frozen.0);
        let mut l = DisplayList::default();
        paint::Draw.paint(&img, &mut l);
        assert_eq!(l.cmds.iter().filter(|c| matches!(c,Cmd::Image(i) if i.dst.w==12.&&i.tint.g==0.)).count(), 2);
        system(&o).reset(&o);
        let mut l = DisplayList::default();
        paint::Draw.paint(&img, &mut l);
        assert!(l.cmds.is_empty());
        o.destroy()
    }
}

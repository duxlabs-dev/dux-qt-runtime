use super::*;
fn field(p: &mut Particle, mode: f64) -> &mut Point {
    match mode as i32 {
        0 => &mut p.p,
        2 => &mut p.a,
        _ => &mut p.v,
    }
}
fn add(v: &mut Point, d: Point, f: f64) {
    v.x += d.x * f;
    v.y += d.y * f
}
fn apply_one(s: &System, sys: &Obj, o: &Obj, p: &mut Particle, dt: f64, offset: Point) {
    if o.is_class(&AGE) {
        let age = p.life - o.num(age::LEFT) * 0.001;
        if age > p.age {
            if o.flag(age::ADVANCE) {
                p.move_by(age - p.age)
            }
            p.born -= age - p.age;
            p.age = age
        }
    } else if o.is_class(&GRAVITY) {
        let (sin, cos) = o.num(gravity::ANGLE).to_radians().sin_cos();
        add(&mut p.v, Point::new(cos, sin), o.num(gravity::MAG) * dt)
    } else if o.is_class(&FRICTION) {
        let speed = p.v.x.hypot(p.v.y);
        let threshold = o.num(friction::THRESHOLD);
        if speed > threshold && speed > 0. {
            let k = (1. - dt * o.num(friction::FACTOR)).max(threshold.max(0.) / speed);
            p.v.x *= k;
            p.v.y *= k;
        }
    } else if o.is_class(&ATTRACTOR) {
        let d = Point::new(offset.x + o.num(attract::X) - p.p.x, offset.y + o.num(attract::Y) - p.p.y);
        let r = d.x.hypot(d.y);
        if r > 0. {
            let k = match o.num(attract::DIST) as i32 {
                0 => 1. / r,
                2 => r,
                3 => 1. / (r * r),
                4 => 1. / (r * r * r),
                _ => 1.,
            };
            add(field(p, o.num(attract::MODE)), d, k * o.num(attract::STRENGTH) * dt)
        }
    } else if o.is_class(&WANDER) {
        let a = o.num(wander::PACE);
        let r = &s.random;
        let v = field(p, o.num(wander::MODE));
        let next = |v: f64, slot| {
            let bound = o.num(slot).abs();
            if bound == 0. || bound.is_nan() { v } else { (v + r.vary(a * dt)).clamp(-bound, bound) }
        };
        v.x = next(v.x, wander::X);
        v.y = next(v.y, wander::Y)
    } else if o.is_class(&TURBULENCE) {
        let u = (p.p.x - offset.x) / o.num(base::WIDTH).max(1.);
        let v = (p.p.y - offset.y) / o.num(base::HEIGHT).max(1.);
        let force = if let Some(c) = node(o).resources.pixel(turb::SOURCE, u, v) {
            Point::new(f64::from(c.r) * 2. - 1., f64::from(c.g) * 2. - 1.)
        } else {
            Point::new((v * 7. + s.time.get()).sin(), (u * 7. - s.time.get()).cos())
        };
        add(&mut p.v, force, o.num(turb::STRENGTH) * dt)
    } else if o.is_class(&GOAL) || o.is_class(&SPRITE_GOAL) {
        let dest = o.string(goal::NAME);
        if o.is_class(&SPRITE_GOAL) && !o.flag(sprite_goal::SYSTEM_STATES) {
            p.sprite = dest
        } else if p.group != dest {
            if o.flag(goal::JUMP) {
                p.group = dest;
                p.group_time = 0.
            } else {
                p.goal = dest
            }
        }
    } else if o.is_class(&CUSTOM) {
        for (i, id) in [custom::P, custom::V, custom::A].into_iter().enumerate() {
            let Some(d) = o.obj(id).filter(|v| !std::ptr::eq(v.ty().class, &DIRECTION)) else { continue };
            let delta = s.random.direction(Some(&d), p.p, sys);
            let dst = field(p, i as f64);
            if o.flag(custom::REL) { add(dst, delta, dt) } else { *dst = delta }
        }
    }
}
pub(super) fn apply(s: &System, sys: &Obj, nodes: &[Obj], dt: f64, ps: &mut [Particle]) {
    for o in nodes.iter().filter(|o| o.is_class(&AFFECTOR) && o.flag(base::ENABLED)) {
        let center = origin(o, sys);
        let bounds = item::local_rect(o).translate(center.x, center.y);
        let allowed = strings(o, aff::GROUPS);
        let collisions = strings(o, aff::COLLIDE);
        let once = o.flag(aff::ONCE);
        let shape = o.obj(aff::SHAPE);
        let scripted = o.is_class(&CUSTOM) && o.is_listened(custom::APPLY);
        let n = node(o);
        let mut selected = vec![];
        for i in 0..ps.len() {
            let p = &ps[i];
            if (!allowed.is_empty() && !allowed.contains(&p.group))
                || p.life <= 0.
                || p.age >= p.life
                || !sample::contains(shape.as_ref(), bounds, p.p)
            {
                continue;
            }
            if !collisions.is_empty()
                && !ps.iter().any(|q| {
                    q.id != p.id
                        && collisions.contains(&q.group)
                        && (q.p.x - p.p.x).hypot(q.p.y - p.p.y) < (p.size() + q.size()) * 0.5
                })
            {
                continue;
            }
            if once && !n.seen.borrow_mut().insert(p.id) {
                continue;
            }
            let p = &mut ps[i];
            apply_one(s, sys, o, p, if once { 1. } else { dt }, center);
            if scripted {
                selected.push(i)
            }
            if o.is_listened(aff::AFFECTED) {
                o.emit(aff::AFFECTED, &[p.p.x.into(), p.p.y.into()])
            }
        }
        if !selected.is_empty() {
            let mut batch = selected.iter().map(|&i| std::mem::take(&mut ps[i])).collect::<Vec<_>>();
            data::signal(o, custom::APPLY, &mut batch, None, Some(if once { 1. } else { dt }));
            for (i, p) in selected.into_iter().zip(batch) {
                ps[i] = p
            }
        }
        if once {
            let mut seen = n.seen.borrow_mut();
            if seen.len() > ps.len() * 2 {
                let live = ps.iter().map(|p| p.id).collect::<HashSet<_>>();
                seen.retain(|id| live.contains(id))
            }
        }
    }
    let states =
        nodes.iter().filter(|o| o.is_class(&GROUP)).map(|o| (o.string(group::NAME), o)).collect::<HashMap<_, _>>();
    if states.is_empty() {
        return;
    }
    for p in ps {
        let Some(g) = states.get(&p.group) else { continue };
        if p.group_time == 0. {
            let duration = g.num(group::DURATION);
            if duration < 0. {
                continue;
            }
            let ms = duration + s.random.vary(g.num(group::VAR));
            p.group_time = (ms * 0.001 * if g.flag(group::RANDOM) { s.random.unit() } else { 1. }).max(0.001);
        }
        p.group_time -= dt;
        if p.group_time > 0. {
            continue;
        }
        p.group_time = 0.;
        let Value::Js(to) = g.get(group::TO) else { continue };
        let weights = g.engine().js().entries(&to);
        let total: f64 = weights.iter().map(|(_, v)| v.number().max(0.)).sum();
        let mut roll = s.random.unit() * total;
        let target = weights.iter().find(|(k, _)| *k == p.goal).or_else(|| {
            weights.iter().find(|(_, v)| {
                roll -= v.number().max(0.);
                roll < 0.
            })
        });
        if let Some((name, _)) = target {
            p.group = name.clone();
            if p.group == p.goal {
                p.goal = Rc::default()
            }
            if let Some(next) = states.get(name) {
                next.emit(group::ENTERED, &[])
            }
        }
    }
}

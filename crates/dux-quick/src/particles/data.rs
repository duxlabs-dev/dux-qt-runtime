//! Materialize QML wrappers only for handlers that observe particle data.
use super::*;
use dux_engine::SigId;
class! {
    DATA "particle",mod d{
        props {
            X0 "initialX":Ty::Real; VX0 "initialVX":Ty::Real; AX0 "initialAX":Ty::Real;
            Y0 "initialY":Ty::Real; VY0 "initialVY":Ty::Real; AY0 "initialAY":Ty::Real;
            T "t":Ty::Real; SIZE "startSize":Ty::Real; END "endSize":Ty::Real; LIFE "lifeSpan":Ty::Real;
            ROT "rotation":Ty::Real; SPEED "rotationVelocity":Ty::Real; AUTO "autoRotate":Ty::Bool; UPDATE "update":Ty::Bool;
            XX "xDeformationVectorX":Ty::Real; YX "yDeformationVectorX":Ty::Real;
            XY "xDeformationVectorY":Ty::Real; YY "yDeformationVectorY":Ty::Real;
            ANIM "animationIndex":Ty::Real; MS "frameDuration":Ty::Real; FRAME "frameAt":Ty::Real;
            COUNT "frameCount":Ty::Real; START "animationT":Ty::Real;
            X "x":Ty::Real; VX "vx":Ty::Real; AX "ax":Ty::Real;
            Y "y":Ty::Real; VY "vy":Ty::Real; AY "ay":Ty::Real;
            R "red":Ty::Real; G "green":Ty::Real; B "blue":Ty::Real; A "alpha":Ty::Real;
            LEFT "lifeLeft":Ty::Real,flag::READONLY; CURRENT "currentSize":Ty::Real,flag::READONLY;
        }
        methods{ "discard"=>|o,_|{o.set(LIFE,0.);Ok(Value::Undefined)}; }
    }
}
use d::*;
fn wrap(o: &Obj, p: &Particle) -> Obj {
    let v = Obj::of(o.engine(), &DATA);
    v.set_script_owned(true);
    let t = p.age;
    for (i, n) in [
        p.p.x - (p.v.x - 0.5 * p.a.x * t) * t,
        p.v.x - p.a.x * t,
        p.a.x,
        p.p.y - (p.v.y - 0.5 * p.a.y * t) * t,
        p.v.y - p.a.y * t,
        p.a.y,
        p.born,
        p.size,
        p.end,
        p.life,
        p.rotation,
        p.speed,
        0.,
        0.,
        p.basis[0].x,
        p.basis[1].x,
        p.basis[0].y,
        p.basis[1].y,
        p.frame[0],
        p.frame[1],
        p.frame[2],
        p.frame[3],
        p.frame[4],
        p.p.x,
        p.v.x,
        p.a.x,
        p.p.y,
        p.v.y,
        p.a.y,
        p.color.r.into(),
        p.color.g.into(),
        p.color.b.into(),
        p.color.a.into(),
        p.life - p.age,
        p.size(),
    ]
    .into_iter()
    .enumerate()
    {
        if !matches!(i, AUTO | UPDATE) {
            v.set_quiet(i, f64::from(n as f32))
        }
    }
    v.set_quiet(AUTO, p.auto);
    v
}
fn commit(p: &mut Particle, v: &Obj) {
    let t = p.age;
    let read = |i: Slot, x: f64, vel: f64, acc: f64| {
        let changed = |slot: Slot, was: f64| Some(v.num(slot)).filter(|n| *n != f64::from(was as f32));
        let starts = [(X0, x - (vel - 0.5 * acc * t) * t), (VX0, vel - acc * t), (AX0, acc)];
        let (x1, vel1, acc1) = if starts.iter().any(|(slot, was)| changed(i + slot, *was).is_some()) {
            let [x0, vel0, acc0] = starts.map(|(slot, _)| v.num(i + slot));
            (x0 + (vel0 + 0.5 * acc0 * t) * t, vel0 + acc0 * t, acc0)
        } else {
            (x, vel, acc)
        };
        (changed(i + X, x).unwrap_or(x1), changed(i + VX, vel).unwrap_or(vel1), changed(i + AX, acc).unwrap_or(acc1))
    };
    (p.p.x, p.v.x, p.a.x) = read(0, p.p.x, p.v.x, p.a.x);
    (p.p.y, p.v.y, p.a.y) = read(Y0, p.p.y, p.v.y, p.a.y);
    if v.num(T) != f64::from(p.born as f32) {
        p.age += p.born - v.num(T);
        p.born = v.num(T);
    }
    p.life = v.num(LIFE);
    p.size = v.num(SIZE);
    p.end = v.num(END);
    p.rotation = v.num(ROT);
    p.speed = v.num(SPEED);
    p.auto = v.flag(AUTO);
    p.basis = [Point::new(v.num(XX), v.num(XY)), Point::new(v.num(YX), v.num(YY))];
    p.frame = std::array::from_fn(|i| v.num(ANIM + i));
    let c = |id| v.num(id).clamp(0., 1.) as f32;
    p.color = Color::rgba(c(R), c(G), c(B), c(A));
}
pub(super) fn signal(o: &Obj, id: SigId, particles: &mut [Particle], parent: Option<&mut Particle>, dt: Option<f64>) {
    let list = particles.iter().map(|p| wrap(o, p)).collect::<Vec<_>>();
    let mut args = vec![Value::from(list.iter().cloned().map(Value::Object).collect::<Vec<_>>())];
    let other = parent.as_ref().map(|p| wrap(o, p));
    if let Some(v) = &other {
        args.push(Value::Object(v.clone()))
    }
    if let Some(t) = dt {
        args.push(t.into())
    }
    o.emit(id, &args);
    for (p, v) in particles.iter_mut().zip(list) {
        commit(p, &v)
    }
    if let Some(p) = parent {
        commit(p, &other.unwrap())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::create;

    fn edited(edit: impl FnOnce(&Obj)) -> (Particle, Particle) {
        let o = create("import QtQuick\nItem {}");
        let aged = || Particle {
            age: 0.3,
            p: Point::new(0.1, 0.2),
            v: Point::new(0.7, 0.3),
            a: Point::new(0.6, 0.),
            ..Default::default()
        };
        let (before, mut after) = (aged(), aged());
        let v = wrap(&o, &before);
        edit(&v);
        commit(&mut after, &v);
        (before, after)
    }

    #[test]
    fn an_untouched_particle_keeps_its_values() {
        let (before, after) = edited(|_| ());
        assert_eq!((after.p, after.v, after.a), (before.p, before.v, before.a));
    }

    #[test]
    fn a_new_acceleration_moves_nothing_at_once() {
        let (before, after) = edited(|v| v.set(AX, 100.));
        assert_eq!((after.p, after.v, after.a.x), (before.p, before.v, 100.));
    }

    #[test]
    fn a_new_start_counts_from_birth() {
        let (before, after) = edited(|v| v.set(VX0, 5.));
        assert!((after.v.x - (5. + 0.6 * 0.3)).abs() < 1e-6);
        assert_eq!((after.p.y, after.v.y), (before.p.y, before.v.y));
    }
}

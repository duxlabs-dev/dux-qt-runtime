//! Damped springs, advanced exactly for any length of time.
//!
//! Ported from src/core/spring.hpp of dux-qt-runtime (LGPL-3.0-only).

/// `[dd, dv, vd, vv]`, which advance the displacement and velocity of a spring by `seconds`:
/// `displacement' = dd * displacement + dv * velocity`, `velocity' = vd * displacement + vv * velocity`.
///
/// All zero, which ends the motion, if an argument is not finite.
pub fn spring_coefficients(stiffness: f64, damping: f64, mass: f64, seconds: f64) -> [f64; 4] {
    if ![stiffness, damping, mass, seconds].iter().all(|v| v.is_finite()) {
        return [0.0; 4];
    }
    if seconds <= 0.0 {
        return [1.0, 0.0, 0.0, 1.0];
    }

    let inverse_mass = 1.0 / mass.max(0.001);
    let omega_squared = stiffness.max(0.0) * inverse_mass;
    let decay = damping.max(0.0) * inverse_mass / 2.0;
    let discriminant = decay * decay - omega_squared;
    let tolerance = 1e-10 * omega_squared.max(1.0);
    if discriminant > tolerance {
        let root = discriminant.sqrt();
        // The difference of two close numbers would lose precision.
        let slow = -omega_squared / (decay + root);
        let fast = -decay - root;
        let (slow_exp, fast_exp) = ((slow * seconds).exp(), (fast * seconds).exp());
        let divisor = slow - fast;
        let b = (slow_exp - fast_exp) / divisor;
        return [
            (-fast * slow_exp + slow * fast_exp) / divisor,
            b,
            -omega_squared * b,
            (slow * slow_exp - fast * fast_exp) / divisor,
        ];
    }

    let envelope = (-decay * seconds).exp();
    let (cosine, sine) = if discriminant < -tolerance {
        let frequency = (-discriminant).sqrt();
        ((frequency * seconds).cos(), (frequency * seconds).sin() / frequency)
    } else {
        (1.0, seconds)
    };
    let b = envelope * sine;
    [envelope * cosine + decay * b, b, -omega_squared * b, envelope * cosine - decay * b]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn advance([dd, dv, vd, vv]: [f64; 4], (x, v): (f64, f64)) -> (f64, f64) {
        (dd * x + dv * v, vd * x + vv * v)
    }

    /// Small explicit steps, which any closed form has to agree with.
    fn integrate(stiffness: f64, damping: f64, mass: f64, seconds: f64) -> (f64, f64) {
        let steps = 200_000;
        let dt = seconds / f64::from(steps);
        let accelerate = |x: f64, v: f64| (-stiffness * x - damping * v) / mass;
        (0..steps).fold((1.0, 0.5), |(x, v), _| {
            let middle_v = v + accelerate(x, v) * dt / 2.0;
            let middle_x = x + v * dt / 2.0;
            (x + middle_v * dt, v + accelerate(middle_x, middle_v) * dt)
        })
    }

    #[test]
    fn matches_an_integration_for_every_kind_of_damping() {
        for damping in [0.0, 5.0, 20.0, 20.0001, 60.0] {
            let (x, v) = advance(spring_coefficients(100.0, damping, 1.0, 0.3), (1.0, 0.5));
            let (expected_x, expected_v) = integrate(100.0, damping, 1.0, 0.3);
            assert!((x - expected_x).abs() < 1e-6 && (v - expected_v).abs() < 1e-5, "damping {damping}");
        }
    }

    #[test]
    fn two_steps_are_one_long_step() {
        let start = (3.0, -2.0);
        let half = spring_coefficients(400.0, 28.0, 1.2, 0.008);
        let twice = advance(half, advance(half, start));
        let once = advance(spring_coefficients(400.0, 28.0, 1.2, 0.016), start);
        assert!((twice.0 - once.0).abs() < 1e-12 && (twice.1 - once.1).abs() < 1e-10);
    }

    #[test]
    fn odd_arguments() {
        assert_eq!(spring_coefficients(f64::NAN, 1.0, 1.0, 1.0), [0.0; 4]);
        assert_eq!(spring_coefficients(1.0, 1.0, 1.0, f64::INFINITY), [0.0; 4]);
        assert_eq!(spring_coefficients(1.0, 1.0, 1.0, 0.0), [1.0, 0.0, 0.0, 1.0]);
        assert_eq!(spring_coefficients(-5.0, 0.0, 0.0, 2.0), [1.0, 2.0, -0.0, 1.0]);
    }
}

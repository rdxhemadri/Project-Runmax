//! VDOT: one number that turns a race result into training paces.
//!
//! Jack Daniels' system is the most widely used pace prescription in distance
//! running, and its public form is two equations plus a definition, not a
//! lookup table:
//!
//! * Oxygen cost of running at velocity `v` (m/min):
//!   `VO2 = -4.60 + 0.182258·v + 0.000104·v²` (Daniels & Gilbert 1979)
//! * Fraction of VO2max sustainable for `t` minutes:
//!   `%VO2max = 0.80 + 0.1894393·e^(-0.012778·t) + 0.2989558·e^(-0.1932605·t)`
//! * `VDOT = VO2(race velocity) / %VO2max(race duration)`
//!
//! Training paces are then found by **solving the first equation** for the
//! velocity that costs a given fraction of VDOT. Implementing the equations
//! instead of embedding a 60-row table costs ~1 KB, cannot go stale, and lets
//! the app interpolate for any race distance — which the table cannot.
//!
//! Sanity check used as a test: a 20:00 5K gives VDOT ≈ 49.8, threshold pace
//! 4:16/km and repetition pace ≈ 3:42/km, which matches the published VDOT 50
//! row (T 4:14, R 3:38) to within a few seconds.
//!
//! Two honest caveats, both surfaced in the UI copy:
//!
//! * VDOT assumes a well-paced maximal effort. A time trial run in the middle of
//!   a training week underestimates fitness.
//! * The %VO2max curve is fitted to track performances; it is a model, not a
//!   measurement. Treat the paces as bands (they are), not as exact demands.

/// Oxygen cost of running, ml·kg⁻¹·min⁻¹, at `v` metres per minute.
pub fn vo2_at_velocity(v_m_per_min: f64) -> f64 {
    -4.60 + 0.182258 * v_m_per_min + 0.000104 * v_m_per_min * v_m_per_min
}

/// Fraction of VO2max sustainable for a maximal effort of `t_min` minutes.
pub fn sustainable_fraction(t_min: f64) -> f64 {
    0.80 + 0.1894393 * (-0.012778 * t_min).exp() + 0.2989558 * (-0.1932605 * t_min).exp()
}

/// VDOT from a race or time trial.
pub fn vdot_from_race(distance_m: f64, time_s: f64) -> f64 {
    if !distance_m.is_finite() || !time_s.is_finite() || distance_m <= 0.0 || time_s <= 0.0 {
        return f64::NAN;
    }
    let v = distance_m / (time_s / 60.0);
    let frac = sustainable_fraction(time_s / 60.0);
    if frac <= 0.0 {
        return f64::NAN;
    }
    vo2_at_velocity(v) / frac
}

/// Velocity (m/min) that costs `fraction` of `vdot`.
///
/// Solves `0.000104·v² + 0.182258·v - (4.60 + target) = 0` for the positive
/// root. Returns NaN for impossible inputs.
pub fn velocity_at_fraction(vdot: f64, fraction: f64) -> f64 {
    if !vdot.is_finite() || !fraction.is_finite() || vdot <= 0.0 || fraction <= 0.0 {
        return f64::NAN;
    }
    let target_vo2 = vdot * fraction;
    let a = 0.000104;
    let b = 0.182258;
    let c = -(4.60 + target_vo2);
    let disc = b * b - 4.0 * a * c;
    if disc <= 0.0 {
        return f64::NAN;
    }
    (-b + disc.sqrt()) / (2.0 * a)
}

/// Pace in seconds per km at `fraction` of `vdot`.
pub fn pace_at_fraction(vdot: f64, fraction: f64) -> f64 {
    let v = velocity_at_fraction(vdot, fraction);
    if !v.is_finite() || v <= 0.0 {
        f64::NAN
    } else {
        1000.0 / v * 60.0
    }
}

/// The five classic training paces, as `(fast, slow)` bands in s/km.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrainingPaces {
    pub vdot: f64,
    /// Easy / long: 59-74 % VDOT.
    pub easy: (f64, f64),
    /// Marathon: 75-84 %.
    pub marathon: (f64, f64),
    /// Threshold: 83-88 %.
    pub threshold: (f64, f64),
    /// Interval (VO2max): 95-100 %.
    pub interval: (f64, f64),
    /// Repetition (speed): 105-110 %.
    pub repetition: (f64, f64),
}

impl TrainingPaces {
    /// All five bands for a VDOT. Bands are `(faster_pace, slower_pace)`.
    pub fn from_vdot(vdot: f64) -> Self {
        Self {
            vdot,
            easy: (pace_at_fraction(vdot, 0.74), pace_at_fraction(vdot, 0.59)),
            marathon: (pace_at_fraction(vdot, 0.84), pace_at_fraction(vdot, 0.75)),
            threshold: (pace_at_fraction(vdot, 0.88), pace_at_fraction(vdot, 0.83)),
            interval: (pace_at_fraction(vdot, 1.00), pace_at_fraction(vdot, 0.95)),
            repetition: (pace_at_fraction(vdot, 1.10), pace_at_fraction(vdot, 1.05)),
        }
    }

    pub fn from_race(distance_m: f64, time_s: f64) -> Self {
        Self::from_vdot(vdot_from_race(distance_m, time_s))
    }

    /// True when every band resolved (i.e. the VDOT was usable).
    pub fn is_valid(&self) -> bool {
        self.easy.0.is_finite() && self.repetition.1.is_finite()
    }
}

/// Equivalent race time at another distance for a given VDOT, found by
/// bisection on the VDOT equation itself.
///
/// This differs from Riegel in a useful way: Riegel needs a *result*, VDOT
/// needs a *fitness level*, and the two disagree most at distances far from the
/// original. The coach uses Riegel for "what does this 10K say about a half"
/// and VDOT for "what paces should this athlete train at".
pub fn equivalent_time(vdot: f64, distance_m: f64) -> f64 {
    if !vdot.is_finite() || vdot <= 0.0 || !distance_m.is_finite() || distance_m <= 0.0 {
        return f64::NAN;
    }
    // Bracket the answer between 8 m/s and 1 m/s, then bisect: VDOT decreases
    // monotonically as the finish time grows.
    let mut lo = distance_m / 8.0;
    let mut hi = distance_m / 1.0;
    for _ in 0..80 {
        let mid = 0.5 * (lo + hi);
        let v = vdot_from_race(distance_m, mid);
        if !v.is_finite() {
            return f64::NAN;
        }
        if v > vdot {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    0.5 * (lo + hi)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vdot_of_a_known_5k() {
        // 20:00 for 5 km is VDOT ~49.8 on the published tables.
        let v = vdot_from_race(5000.0, 1200.0);
        assert!((v - 49.8).abs() < 0.4, "got {v}");
    }

    #[test]
    fn faster_race_means_higher_vdot() {
        assert!(vdot_from_race(5000.0, 1140.0) > vdot_from_race(5000.0, 1200.0));
        // Same pace held for twice as long is a *better* performance, so the
        // model must rate it higher; a slower 10K must rate lower.
        assert!(vdot_from_race(10_000.0, 2400.0) > vdot_from_race(5000.0, 1200.0));
        assert!(vdot_from_race(10_000.0, 2600.0) < vdot_from_race(5000.0, 1200.0));
    }

    #[test]
    fn training_paces_match_the_tables() {
        let p = TrainingPaces::from_vdot(50.0);
        assert!(p.is_valid());
        // Daniels VDOT 50: T ~4:14/km, R ~3:38/km, E ~5:20/km.
        assert!((p.threshold.0 / 60.0 - 4.27).abs() < 0.15, "T {:?}", p.threshold);
        assert!((p.repetition.0 / 60.0 - 3.62).abs() < 0.15, "R {:?}", p.repetition);
        assert!((p.easy.1 / 60.0 - 5.6).abs() < 0.35, "E {:?}", p.easy);
        // Bands must be ordered fast -> slow, and E slower than T.
        assert!(p.easy.0 > p.threshold.1);
        assert!(p.interval.0 < p.threshold.0);
        assert!(p.repetition.0 < p.interval.0);
    }

    #[test]
    fn equivalent_time_round_trips() {
        let vdot = vdot_from_race(5000.0, 1200.0);
        let t10 = equivalent_time(vdot, 10_000.0);
        assert!(
            (vdot_from_race(10_000.0, t10) - vdot).abs() < 1e-4,
            "{} vs {vdot}",
            vdot_from_race(10_000.0, t10)
        );
        // Slightly slower than Riegel's 1.06 exponent, which is the known
        // difference between the two models.
        assert!(t10 > 1200.0 * 2.0 && t10 < 2600.0, "got {t10}");
        // Back to 5K should reproduce the original within a second.
        assert!((equivalent_time(vdot, 5000.0) - 1200.0).abs() < 2.0);
    }

    #[test]
    fn degenerate_inputs_are_nan() {
        assert!(vdot_from_race(0.0, 1200.0).is_nan());
        assert!(vdot_from_race(5000.0, 0.0).is_nan());
        assert!(pace_at_fraction(f64::NAN, 0.8).is_nan());
        assert!(equivalent_time(0.0, 5000.0).is_nan());
    }
}

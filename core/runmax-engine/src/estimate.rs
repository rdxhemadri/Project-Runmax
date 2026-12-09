//! Phone-only estimation: heart rate and cadence without a strap.
//!
//! A phone gives speed and grade, not blood. So this module does not pretend to
//! measure: it converts the mechanical work the athlete is doing into the heart
//! rate that work *usually* costs, and it says so in the UI. The chain is
//! published exercise physiology, not a guess:
//!
//! 1. **Oxygen cost of running** (Daniels & Gilbert, the same equation VDOT is
//!    built from): `VO2 = −4.60 + 0.182258·S + 0.000104·S² + 0.9·S·G`, with S
//!    in m/min and G the fractional grade. The uphill term is ACSM's 0.9 per
//!    metre climbed per kg; negative grades are clamped because downhill cost
//!    is not linear and the equations do not model it.
//!    Using ACSM's flat `0.2·S + 3.5` here would double-count running economy:
//!    ACSM costs ~43 ml/kg/min at 12 km/h where Daniels costs ~36, so the
//!    resulting fraction of VO2max would be inflated by ~20 %. One equation,
//!    the one VDOT is defined with, keeps the chain consistent.
//! 2. **Fraction of VO2max**: `VO2 / VDOT`, because Daniels' VDOT is defined as
//!    the VO2max that explains a race performance.
//! 3. **Fraction of heart-rate reserve** (Swain et al. 1998, treadmill):
//!    `%HRR = 1.10·%VO2max − 6.1`, inverted and clamped to 15-100 %.
//! 4. **Karvonen**: `HR = rest + %HRR·(max − rest)`.
//! 5. **Cardiac drift**: heart rate creeps up 0.15 %/min after the first ten
//!    minutes at constant pace (measured +7 % over a 60 min treadmill run).
//!
//! Accuracy, stated honestly: between-person error of a speed-to-HR model is
//! ~14-17 bpm, because running economy varies ±10 % at the same pace. After a
//! few runs the athlete's own threshold and max HR remove most of that, leaving
//! ~7-10 bpm. It is good enough to show a zone; it is not good enough to train
//! a lab protocol on. The app labels every such number "est".
//!
//! Cadence uses the measured self-selected relation, not a stride-length guess:
//! 169 spm at 2.68 m/s and 178 spm at 3.83 m/s (Leacox et al. 2025), i.e.
//! ~7.6 spm per m/s. The spread between runners is ±8 spm, so this is a
//! sanity check and a display fallback, not a coaching target.

/// Oxygen cost of running on a grade, ml·kg⁻¹·min⁻¹. Daniels' flat equation
/// plus ACSM's vertical term.
///
/// Returns NaN below jogging pace, where the running equation is invalid, and
/// clamps downhill to flat.
pub fn vo2_from_speed_grade(speed_mps: f64, grade: f64) -> f64 {
    if !speed_mps.is_finite() || speed_mps < 1.4 {
        return f64::NAN;
    }
    let s = speed_mps * 60.0;
    let g = if grade.is_finite() { grade.max(0.0) } else { 0.0 };
    (-4.60 + 0.182258 * s + 0.000104 * s * s + 0.9 * s * g).max(3.5)
}

/// VDOT implied by a threshold pace, treating LT2 as a ~60 min race.
///
/// Threshold pace is the fastest pace sustainable for about an hour, so the
/// distance covered in 3600 s at that pace is a race result by definition. This
/// keeps the app usable with one number, which every runner knows.
pub fn vdot_from_threshold_pace(threshold_pace_s: f64) -> f64 {
    if !threshold_pace_s.is_finite() || threshold_pace_s <= 0.0 {
        return f64::NAN;
    }
    let distance = 3600.0 / threshold_pace_s * 1000.0;
    crate::vdot::vdot_from_race(distance, 3600.0)
}

/// Estimated heart rate, bpm. NaN when there is not enough to work with.
pub fn estimated_hr(
    speed_mps: f64,
    grade: f64,
    vdot: f64,
    max_hr: f64,
    rest_hr: f64,
    elapsed_s: f64,
) -> f64 {
    if !vdot.is_finite() || vdot <= 0.0 || !max_hr.is_finite() || max_hr <= 0.0 {
        return f64::NAN;
    }
    let vo2 = vo2_from_speed_grade(speed_mps, grade);
    if !vo2.is_finite() {
        return f64::NAN;
    }
    let pct_vo2max = (vo2 / vdot).clamp(0.0, 1.10);
    let mut pct_hrr = 1.10 * pct_vo2max - 0.061;
    // Cardiac drift, only after the warm-up window.
    let t = if elapsed_s.is_finite() { elapsed_s } else { 0.0 };
    let drift = 1.0 + 0.0015 * (t - 600.0).max(0.0);
    pct_hrr = (pct_hrr * drift.min(1.15)).clamp(0.15, 1.0);
    let rest = if rest_hr.is_finite() && rest_hr > 20.0 {
        rest_hr
    } else {
        60.0
    };
    (rest + pct_hrr * (max_hr - rest)).clamp(rest, max_hr)
}

/// Estimated cadence from speed, spm. NaN below a jog.
pub fn estimated_cadence(speed_mps: f64) -> f64 {
    if !speed_mps.is_finite() || speed_mps < 1.4 {
        return f64::NAN;
    }
    (169.2 + 7.57 * (speed_mps - 2.68)).clamp(140.0, 205.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vo2_matches_the_daniels_equation() {
        // 12 km/h (200 m/min), flat: -4.60 + 36.45 + 4.16 = 36.01
        let flat = vo2_from_speed_grade(200.0 / 60.0, 0.0);
        assert!((flat - 36.01).abs() < 0.05, "{flat}");
        // +2 % adds ACSM's vertical term 0.9*200*0.02 = 3.6
        let up = vo2_from_speed_grade(200.0 / 60.0, 0.02);
        assert!((up - 39.61).abs() < 0.05, "{up}");
    }

    #[test]
    fn downhill_is_clamped_not_extrapolated() {
        let flat = vo2_from_speed_grade(3.0, 0.0);
        let down = vo2_from_speed_grade(3.0, -0.08);
        assert!((flat - down).abs() < 1e-9);
    }

    #[test]
    fn threshold_vdot_is_about_forty_for_five_minutes() {
        let v = vdot_from_threshold_pace(300.0);
        assert!((v - 40.6).abs() < 1.5, "{v}");
    }

    #[test]
    fn estimated_hr_rises_with_speed_and_sits_in_range() {
        let vdot = vdot_from_threshold_pace(300.0);
        let easy = estimated_hr(2.6, 0.0, vdot, 190.0, 52.0, 600.0);
        let steady = estimated_hr(3.33, 0.0, vdot, 190.0, 52.0, 600.0);
        let hard = estimated_hr(3.9, 0.0, vdot, 190.0, 52.0, 600.0);
        assert!(easy < steady && steady < hard, "{easy} < {steady} < {hard}");
        // Easy at 6:24/km and threshold at 5:00/km should land in the usual
        // broad bands: ~65 % and ~85 % of heart-rate reserve.
        assert!(easy > 125.0 && easy < 155.0, "{easy}");
        assert!(steady > 160.0 && steady < 180.0, "{steady}");
        assert!(hard <= 190.0, "{hard}");
    }

    #[test]
    fn drift_raises_hr_over_a_long_run() {
        let vdot = vdot_from_threshold_pace(300.0);
        let early = estimated_hr(3.0, 0.0, vdot, 190.0, 52.0, 600.0);
        let late = estimated_hr(3.0, 0.0, vdot, 190.0, 52.0, 5400.0);
        assert!(late > early + 1.0, "{early} -> {late}");
        assert!(late - early < 20.0, "{early} -> {late}");
    }

    #[test]
    fn cadence_matches_the_anchors() {
        assert!((estimated_cadence(2.68) - 169.2).abs() < 0.2);
        assert!((estimated_cadence(3.83) - 177.9).abs() < 0.3);
        assert!(estimated_cadence(0.5).is_nan());
    }

    #[test]
    fn degenerate_inputs_are_nan() {
        assert!(estimated_hr(3.0, 0.0, f64::NAN, 190.0, 52.0, 0.0).is_nan());
        assert!(vdot_from_threshold_pace(0.0).is_nan());
        assert!(vo2_from_speed_grade(1.0, 0.0).is_nan());
    }
}

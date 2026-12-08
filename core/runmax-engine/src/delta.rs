//! The motorsport delta, for runners.
//!
//! A racing driver's delta is not "you are 2 km/h slow". It is **time relative
//! to a reference at the same point on the track**: +0.4 means you have lost
//! four tenths since the last split, and it is immediately actionable because
//! it accumulates the way the race does.
//!
//! The running analogue has two parts, and Runmax implements both:
//!
//! 1. [`schedule_delta`] - **cumulative schedule delta**. At 7.0 km of a 10 km
//!    at 4:30/km you should be at 31:30; if the clock says 31:44 you are
//!    14 s down, and that is a different, calmer message than "your current
//!    pace is 8 s/km off", because GPS noise does not move a cumulative sum the
//!    way it moves an instantaneous derivative. It also yields the only number
//!    that matters late in a race: **the pace you now need**.
//! 2. [`DPrime`] - **anaerobic reserve balance**. Every second above critical
//!    speed spends a finite distance reserve D′; below it, the reserve
//!    reconstitutes exponentially. This is the "fuel gauge" that tells the
//!    coach whether the athlete can afford the target or must ease before the
//!    last 3 km, instead of after.
//!
//! D′ balance literature (running-specific constants):
//!
//! * `W'bal = W' - Σ W'exp · exp(-(t-u)/τ)` — Skiba et al. 2012, the model that
//!   is validated for intermittent exercise.
//! * Running reconstitution is exponential and recovery-intensity dependent:
//!   τ ≈ 119 s at light, 190 s at moderate and 336 s at heavy recovery
//!   intensity, described by `τ = 372·e^(-0.02·D)` (van der Water/Chorley
//!   running adaptation, reproduced in the 2026 *Sports Medicine* scoping
//!   review of critical speed and D′ in running).
//! * The model predicts time-to-exhaustion during over-ground intermittent
//!   running to within ~4 % (Sports Medicine 2019 study of the 30-15 IFT), which
//!   is good enough to pace a session with, and *not* good enough to promise a
//!   finishing time from. The coach therefore treats it as a risk signal.
//!
//! Everything is pure arithmetic: no allocation, no clock.

/// Default D′ for a trained runner, metres. Literature values cluster around
/// 150-250 m for runners with a threshold pace near 4-5 min/km; 200 m is a
/// deliberately conservative middle.
pub const DEFAULT_D_PRIME_M: f64 = 200.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeltaStatus {
    /// Meaningfully ahead of schedule.
    Ahead,
    OnSchedule,
    Behind,
}

/// Cumulative time delta against a constant-pace schedule.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PaceDelta {
    /// Time the schedule says it should have taken to reach `distance_m`.
    pub expected_s: f64,
    /// Actual elapsed time.
    pub actual_s: f64,
    /// `actual - expected`. Positive = behind schedule.
    pub delta_s: f64,
    /// Finish time projected from the current pace, decayed toward the target.
    pub projected_finish_s: f64,
    /// Pace needed over the remaining distance to still hit the goal time.
    pub required_pace_s_per_km: f64,
    /// Distance left, metres.
    pub remaining_m: f64,
    /// False when the inputs cannot support a delta (no goal, no pace).
    pub valid: bool,
}

impl Default for PaceDelta {
    fn default() -> Self {
        Self {
            expected_s: f64::NAN,
            actual_s: f64::NAN,
            delta_s: f64::NAN,
            projected_finish_s: f64::NAN,
            required_pace_s_per_km: f64::NAN,
            remaining_m: f64::NAN,
            valid: false,
        }
    }
}

impl PaceDelta {
    pub fn status(&self, tol_s: f64) -> DeltaStatus {
        if !self.valid {
            return DeltaStatus::OnSchedule;
        }
        if self.delta_s < -tol_s {
            DeltaStatus::Ahead
        } else if self.delta_s > tol_s {
            DeltaStatus::Behind
        } else {
            DeltaStatus::OnSchedule
        }
    }

    /// One-line description for a voice cue: "14 seconds down", "6 seconds up".
    pub fn phrase(&self) -> String {
        if !self.valid {
            return String::new();
        }
        let s = self.delta_s.abs().round() as i64;
        if s < 2 {
            "right on schedule".to_string()
        } else if self.delta_s > 0.0 {
            format!("{s} seconds down")
        } else {
            format!("{s} seconds up")
        }
    }
}

/// Compute the delta against a constant-pace goal.
///
/// * `elapsed_s` - moving time so far.
/// * `distance_m` - distance so far.
/// * `goal_distance_m` - total distance (NaN or <= 0 disables).
/// * `goal_pace_s` - the schedule's pace, seconds per km.
/// * `recent_pace_s` - current smoothed pace, seconds per km (may be NaN).
///
/// The projected finish deliberately blends target and current pace (70/30)
/// instead of extrapolating the current pace alone: a single fast kilometre
/// otherwise projects a world record, and a single slow one projects a disaster.
pub fn schedule_delta(
    elapsed_s: f64,
    distance_m: f64,
    goal_distance_m: f64,
    goal_pace_s: f64,
    recent_pace_s: f64,
) -> PaceDelta {
    if !goal_distance_m.is_finite()
        || goal_distance_m <= 0.0
        || !goal_pace_s.is_finite()
        || goal_pace_s <= 0.0
        || !elapsed_s.is_finite()
        || !distance_m.is_finite()
        || elapsed_s < 0.0
    {
        return PaceDelta::default();
    }
    let expected_s = distance_m / 1000.0 * goal_pace_s;
    let remaining_m = (goal_distance_m - distance_m).max(0.0);
    let target_total_s = goal_distance_m / 1000.0 * goal_pace_s;

    // Blend only a sane recent pace; a 2:10/km GPS artefact must not leak in.
    let blend = if recent_pace_s.is_finite()
        && recent_pace_s > goal_pace_s * 0.6
        && recent_pace_s < goal_pace_s * 1.6
    {
        0.3 * recent_pace_s + 0.7 * goal_pace_s
    } else {
        goal_pace_s
    };
    let projected_finish_s = elapsed_s + remaining_m / 1000.0 * blend;

    let required_pace_s_per_km = if remaining_m > 1.0 {
        (target_total_s - elapsed_s).max(0.0) / (remaining_m / 1000.0)
    } else {
        f64::NAN
    };

    PaceDelta {
        expected_s,
        actual_s: elapsed_s,
        delta_s: elapsed_s - expected_s,
        projected_finish_s,
        required_pace_s_per_km,
        remaining_m,
        valid: true,
    }
}

/// Anaerobic distance reserve, in the D′ balance formulation.
///
/// Call [`DPrime::update`] once per accepted fix with the elapsed seconds and
/// the current smoothed speed. Speed above critical speed spends reserve;
/// anything below it reconstitutes reserve exponentially.
#[derive(Clone, Copy, Debug)]
pub struct DPrime {
    dp0: f64,
    remaining: f64,
}

impl DPrime {
    pub fn new(dp0: f64) -> Self {
        let dp0 = if dp0.is_finite() && dp0 > 0.0 {
            dp0
        } else {
            DEFAULT_D_PRIME_M
        };
        Self {
            dp0,
            remaining: dp0,
        }
    }

    pub fn reset(&mut self) {
        self.remaining = self.dp0;
    }

    pub fn capacity_m(&self) -> f64 {
        self.dp0
    }

    pub fn remaining_m(&self) -> f64 {
        self.remaining
    }

    /// Remaining fraction, 0..1. 1.0 is a full tank.
    pub fn fraction(&self) -> f64 {
        if self.dp0 <= 0.0 {
            return f64::NAN;
        }
        (self.remaining / self.dp0).clamp(0.0, 1.0)
    }

    /// Advance the model.
    ///
    /// `speed_mps` is the smoothed speed, `critical_speed_mps` the CS anchor
    /// (≈ LT2 speed). Negative or zero `dt_s` is ignored, and long gaps are
    /// clamped so a paused app does not refill the tank for free.
    pub fn update(&mut self, dt_s: f64, speed_mps: f64, critical_speed_mps: f64) {
        if !dt_s.is_finite() || dt_s <= 0.0 || !speed_mps.is_finite() {
            return;
        }
        let dt = dt_s.min(5.0);
        if critical_speed_mps.is_finite() && critical_speed_mps > 0.0 {
            if speed_mps > critical_speed_mps {
                self.remaining -= (speed_mps - critical_speed_mps) * dt;
            } else {
                let ratio = (speed_mps / critical_speed_mps).clamp(0.0, 1.0);
                let tau = tau_for_recovery(ratio);
                let gain = (self.dp0 - self.remaining) * (1.0 - (-dt / tau).exp());
                self.remaining += gain;
            }
        }
        self.remaining = self.remaining.clamp(0.0, self.dp0);
    }
}

/// Reconstitution time constant for a recovery intensity expressed as
/// `speed / critical_speed`.
///
/// Anchors from the running literature: ~119 s at light (<75 % CS), ~190 s at
/// moderate (~75-90 % CS) and ~336 s at heavy (>90 % CS) recovery. Interpolated
/// linearly between anchors rather than fitted, because a fitted curve on three
/// published means would be false precision.
pub fn tau_for_recovery(speed_over_cs: f64) -> f64 {
    if !speed_over_cs.is_finite() {
        return 190.0;
    }
    let r = speed_over_cs.clamp(0.0, 1.0);
    if r <= 0.75 {
        119.0
    } else if r <= 0.90 {
        119.0 + (r - 0.75) / 0.15 * (190.0 - 119.0)
    } else {
        190.0 + (r - 0.90) / 0.10 * (336.0 - 190.0)
    }
}

/// Adjust a goal pace to what the athlete can actually hold from here.
///
/// Three inputs, each with a bounded effect so the coach can never talk the
/// athlete into a wildly different session:
///
/// * **D′ reserve** - below 20 % with more than a kilometre to go, back off
///   (up to 3 %) rather than preside over a blow-up. Above 60 % with under
///   600 m left, allow 2 % faster for a controlled finish.
/// * **Fade** - if current pace is more than 4 % slower than goal, concede up to
///   4 % of the target. A coach who keeps insisting on a pace the athlete no
///   longer has is just noise.
/// * **Overall clamp** - the returned target is never more than 6 % slower or
///   4 % faster than the goal, so this reads as pacing, not surrender.
pub fn adaptive_target_pace(
    goal_pace_s: f64,
    remaining_m: f64,
    d_prime_fraction: f64,
    recent_pace_s: f64,
) -> f64 {
    if !goal_pace_s.is_finite() || goal_pace_s <= 0.0 {
        return goal_pace_s;
    }
    let mut p = goal_pace_s;

    let fade_ratio = if recent_pace_s.is_finite() && recent_pace_s > 0.0 {
        recent_pace_s / goal_pace_s
    } else {
        1.0
    };
    if fade_ratio > 1.04 && remaining_m > 800.0 {
        p *= 1.0 + ((fade_ratio - 1.0) * 0.5).min(0.04);
    }

    if d_prime_fraction.is_finite() && remaining_m.is_finite() {
        if d_prime_fraction < 0.2 && remaining_m > 1000.0 {
            p *= 1.03;
        } else if d_prime_fraction > 0.6 && remaining_m > 0.0 && remaining_m < 600.0 {
            p *= 0.98;
        }
    }

    p.clamp(goal_pace_s * 0.96, goal_pace_s * 1.06)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delta_is_zero_on_schedule() {
        let d = schedule_delta(1800.0, 6666.666, 10_000.0, 270.0, 270.0);
        assert!(d.valid);
        assert!(d.delta_s.abs() < 0.01, "{}", d.delta_s);
        assert_eq!(d.status(5.0), DeltaStatus::OnSchedule);
        assert!((d.remaining_m - 3333.33).abs() < 0.1);
        assert!((d.required_pace_s_per_km - 270.0).abs() < 0.01);
    }

    #[test]
    fn delta_accumulates_behind_schedule() {
        // 5 km at 5:00/km = 1500 s, but arrived at 1540 s.
        let d = schedule_delta(1540.0, 5000.0, 10_000.0, 300.0, 320.0);
        assert_eq!(d.delta_s, 40.0);
        assert_eq!(d.status(5.0), DeltaStatus::Behind);
        assert!(d.phrase().contains("40 seconds down"));
        // Must now run faster than 5:00 to hit 50:00.
        assert!(d.required_pace_s_per_km < 300.0, "{}", d.required_pace_s_per_km);
    }

    #[test]
    fn delta_clamps_absurd_recent_pace() {
        let sane = schedule_delta(600.0, 2000.0, 5000.0, 300.0, 300.0);
        let absurd = schedule_delta(600.0, 2000.0, 5000.0, 300.0, 60.0);
        assert!(absurd.projected_finish_s > 0.0);
        // A 1:00/km artefact must not project a 15-minute 5k.
        assert!(
            absurd.projected_finish_s > sane.projected_finish_s * 0.8,
            "{} vs {}",
            absurd.projected_finish_s,
            sane.projected_finish_s
        );
    }

    #[test]
    fn invalid_without_goal() {
        assert!(!schedule_delta(10.0, 30.0, f64::NAN, 300.0, 300.0).valid);
        assert!(!schedule_delta(10.0, 30.0, 5000.0, 0.0, 300.0).valid);
        assert!(!schedule_delta(f64::NAN, 30.0, 5000.0, 300.0, 300.0).valid);
    }

    #[test]
    fn d_prime_spends_and_reconstitutes() {
        let mut d = DPrime::new(200.0);
        // 1 min at 1 m/s over CS spends 60 m.
        for _ in 0..60 {
            d.update(1.0, 5.0, 4.0);
        }
        assert!((d.remaining_m() - 140.0).abs() < 1e-6, "{}", d.remaining_m());
        assert!(d.fraction() < 0.75);
        // Easy running refills, and never past capacity.
        for _ in 0..600 {
            d.update(1.0, 2.0, 4.0);
        }
        assert!(d.remaining_m() > 199.0, "{}", d.remaining_m());
        assert!(d.fraction() <= 1.0);
    }

    #[test]
    fn d_prime_floors_at_zero() {
        let mut d = DPrime::new(50.0);
        for _ in 0..100 {
            d.update(1.0, 9.0, 4.0);
        }
        assert_eq!(d.remaining_m(), 0.0);
        assert_eq!(d.fraction(), 0.0);
    }

    #[test]
    fn tau_follows_recovery_intensity() {
        assert_eq!(tau_for_recovery(0.5), 119.0);
        // At critical speed the reserve barely refills: the slowest constant.
        assert_eq!(tau_for_recovery(1.0), 336.0);
        let heavy = tau_for_recovery(0.95);
        assert!(heavy > 190.0 && heavy < 336.0, "{heavy}");
        let mid = tau_for_recovery(0.82);
        assert!(mid > 119.0 && mid < 190.0, "{mid}");
    }

    #[test]
    fn adaptive_target_is_bounded_and_directional() {
        let goal = 300.0;
        let steady = adaptive_target_pace(goal, 5000.0, 0.8, goal);
        assert!((steady - goal).abs() < 1e-9);

        // Empty tank with 3 km left: back off, but only a little.
        let empty = adaptive_target_pace(goal, 3000.0, 0.05, goal);
        assert!(empty > goal && empty <= goal * 1.06, "{empty}");

        // Full tank in the last 400 m: a small licence to push.
        let kick = adaptive_target_pace(goal, 400.0, 0.9, goal);
        assert!(kick < goal && kick >= goal * 0.96, "{kick}");

        // Fading hard: concede some target, capped.
        let fading = adaptive_target_pace(goal, 4000.0, 0.5, goal * 1.20);
        assert!(fading > goal && fading <= goal * 1.06, "{fading}");
    }

    #[test]
    fn adaptive_ignores_missing_data() {
        assert_eq!(adaptive_target_pace(300.0, f64::NAN, f64::NAN, f64::NAN), 300.0);
        assert!(adaptive_target_pace(f64::NAN, 1000.0, 0.5, 300.0).is_nan());
    }
}

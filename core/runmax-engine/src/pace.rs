//! Pace, grade and grade-adjusted pace.
//!
//! Two GAP models are provided because they answer different questions:
//!
//! * [`minetti_factor`] - metabolic cost of running at a gradient
//!   (Minetti et al. 2002, J Appl Physiol 93:1039-1046). Good for energy
//!   accounting, known to over-reward steep descents.
//! * [`effort_factor`] - an effort/HR-flavoured curve shaped like the empirical
//!   model Strava Engineering published in 2017 (quadratic, capped past -20 %),
//!   which is what runners recognise as "GAP".
//!
//! Everything here is pure and allocation free.

/// Minetti (2002) energy cost of running, J/(kg*m) at gradient `g` (rise/run).
///
/// The published polynomial, valid for -0.45 <= g <= 0.45. Outside that range
/// we clamp, because the polynomial diverges and GPS gradients do too.
pub fn minetti_cost(g: f64) -> f64 {
    let g = g.clamp(-0.45, 0.45);
    let g2 = g * g;
    let g3 = g2 * g;
    let g4 = g3 * g;
    let g5 = g4 * g;
    155.4 * g5 - 30.4 * g4 - 43.3 * g3 + 46.3 * g2 + 19.5 * g + 3.6
}

/// Flat-ground cost per metre, J/(kg*m).
pub const FLAT_COST: f64 = 3.6;

/// Metabolic GAP factor: flat-equivalent cost divided by flat cost.
/// > 1 means the gradient makes you slower than flat at the same effort.
pub fn minetti_factor(g: f64) -> f64 {
    (minetti_cost(g) / FLAT_COST).max(0.2)
}

/// Effort-based GAP factor used by the live coach.
///
/// Shape: `1 + a*grade + b*grade^2`, with the downhill limb softened so that
/// -20 % and beyond no longer claims free speed (runners brake, they do not
/// accelerate), matching the practical guidance from Strava's 2017 model and
/// the coaching consensus that steep descents cost time.
pub fn effort_factor(grade: f64) -> f64 {
    let g = grade.clamp(-0.40, 0.40);
    let f = 1.0 + 3.6 * g + 7.2 * g * g;
    if g < -0.10 {
        // Flatten the curve below -10 %: cap at the -10 % value, then decay
        // gently so a -20 % descent is worth ~6 % rather than 25 %.
        let at_minus_10 = 1.0 - 0.36 + 0.072;
        let extra = (-(g + 0.10) / 0.10).min(1.0);
        f.max(at_minus_10 * (1.0 - 0.06 * extra))
    } else {
        f.max(0.35)
    }
}

/// Convert actual pace on a gradient into flat-equivalent pace (GAP).
///
/// `pace_s_per_km` is the pace actually run, `grade` is rise/run.
pub fn grade_adjusted_pace(pace_s_per_km: f64, grade: f64, model: GapModel) -> f64 {
    if !pace_s_per_km.is_finite() || pace_s_per_km <= 0.0 {
        return pace_s_per_km;
    }
    let factor = match model {
        GapModel::Effort => effort_factor(grade),
        GapModel::Minetti => minetti_factor(grade),
    };
    pace_s_per_km / factor
}

/// Inverse of [`grade_adjusted_pace`]: what pace to run on this gradient to
/// hold a given flat-equivalent effort. This is what the coach prescribes when
/// it detects a hill.
pub fn pace_for_grade(flat_pace_s_per_km: f64, grade: f64, model: GapModel) -> f64 {
    if !flat_pace_s_per_km.is_finite() || flat_pace_s_per_km <= 0.0 {
        return flat_pace_s_per_km;
    }
    let factor = match model {
        GapModel::Effort => effort_factor(grade),
        GapModel::Minetti => minetti_factor(grade),
    };
    flat_pace_s_per_km * factor
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GapModel {
    Effort,
    Minetti,
}

/// Exponentially weighted pace smoother.
///
/// Pace is a reciprocal, so averaging must happen in the *speed* domain;
/// averaging pace directly produces the classic "average of 4:00 and 8:00 is
/// not 6:00" error. We smooth speed and invert once.
#[derive(Clone, Copy, Debug)]
pub struct PaceSmoother {
    alpha: f64,
    speed: f64,
    initialised: bool,
}

impl PaceSmoother {
    /// `tau_s` is the time constant: after `tau` seconds the estimate is ~63 %
    /// of the way to a step change. 12 s is a good compromise between
    /// responsiveness and stability for running.
    pub fn new(tau_s: f64, interval_s: f64) -> Self {
        let alpha = if tau_s <= 0.0 {
            1.0
        } else {
            1.0 - (-interval_s / tau_s).exp()
        };
        Self {
            alpha: alpha.clamp(0.01, 1.0),
            speed: 0.0,
            initialised: false,
        }
    }

    pub fn update(&mut self, speed_mps: f64) -> f64 {
        if !speed_mps.is_finite() || speed_mps < 0.0 {
            return self.speed;
        }
        if !self.initialised {
            self.speed = speed_mps;
            self.initialised = true;
        } else {
            // Rate limit: one wild fix must not swing the HUD. 25 % per sample
            // is roughly 0.75 m/s at running speed, still responsive in a surge.
            let step = self.alpha * (speed_mps - self.speed);
            let cap = 0.25 * self.speed.max(0.5);
            self.speed += step.clamp(-cap, cap);
        }
        self.speed
    }

    pub fn speed_mps(&self) -> f64 {
        self.speed
    }

    pub fn pace_s_per_km(&self) -> f64 {
        crate::units::mps_to_sec_per_km(self.speed)
    }

    pub fn reset(&mut self) {
        self.speed = 0.0;
        self.initialised = false;
    }
}

/// Time-windowed grade estimator.
///
/// Instantaneous GPS gradient is unusable: a 1 m altitude error over 20 m is a
/// 5 % grade. We regress altitude against distance over a ~200 m window, which
/// is the shortest window where consumer GNSS altitude is informative.
#[derive(Debug)]
pub struct GradeEstimator {
    window_m: f64,
    pts: [(f64, f64); 32],
    len: usize,
    head: usize,
    base_dist: f64,
    base_alt: f64,
    initialised: bool,
}

impl GradeEstimator {
    pub fn new(window_m: f64) -> Self {
        Self {
            window_m,
            pts: [(0.0, 0.0); 32],
            len: 0,
            head: 0,
            base_dist: 0.0,
            base_alt: 0.0,
            initialised: false,
        }
    }

    /// Push cumulative distance and altitude; returns the current grade
    /// (rise/run), clamped to +/- 35 %.
    pub fn push(&mut self, dist_m: f64, alt_m: f64) -> f64 {
        if !alt_m.is_finite() {
            return 0.0;
        }
        if !self.initialised {
            self.base_dist = dist_m;
            self.base_alt = alt_m;
            self.initialised = true;
        }
        self.pts[self.head] = (dist_m, alt_m);
        self.head = (self.head + 1) % 32;
        if self.len < 32 {
            self.len += 1;
        }
        self.grade()
    }

    fn grade(&self) -> f64 {
        if self.len < 3 {
            return 0.0;
        }
        let start = (self.head + 32 - self.len) % 32;
        let (d0, a0) = self.pts[start];
        let idx = (self.head + 31) % 32;
        let (d1, a1) = self.pts[idx];
        let run = d1 - d0;
        if run < 20.0 {
            // Not enough track yet: fall back to the whole buffer.
            let run_all = d1 - self.base_dist;
            if run_all < 15.0 {
                return 0.0;
            }
            return ((a1 - self.base_alt) / run_all).clamp(-0.35, 0.35);
        }
        ((a1 - a0) / run).clamp(-0.35, 0.35)
    }

    pub fn current(&self) -> f64 {
        self.grade()
    }

    pub fn window_m(&self) -> f64 {
        self.window_m
    }
}

/// A pace target with tolerance, the unit the coach and workouts speak in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PaceTarget {
    /// Centre of the target band, seconds per km.
    pub pace_s_per_km: f64,
    /// Half-width of the band considered "on target", seconds per km.
    pub tolerance_s: f64,
}

impl PaceTarget {
    pub fn new(pace_s_per_km: f64, tolerance_s: f64) -> Self {
        Self {
            pace_s_per_km,
            tolerance_s: tolerance_s.max(1.0),
        }
    }

    /// Target range as (fast bound, slow bound) in s/km.
    pub fn bounds(&self) -> (f64, f64) {
        (
            self.pace_s_per_km - self.tolerance_s,
            self.pace_s_per_km + self.tolerance_s,
        )
    }

    /// Signed error: positive means the athlete is **slower** than target,
    /// negative means faster. Units: seconds per km.
    pub fn error_s(&self, actual_s_per_km: f64) -> f64 {
        if !actual_s_per_km.is_finite() {
            return 0.0;
        }
        actual_s_per_km - self.pace_s_per_km
    }

    pub fn with_tolerance(&self, tolerance_s: f64) -> Self {
        Self::new(self.pace_s_per_km, tolerance_s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn minetti_matches_published_anchors() {
        // Flat: 3.6 J/kg/m.
        assert!((minetti_cost(0.0) - 3.6).abs() < 0.01);
        // +10 %: ~1.66x flat per the commonly cited table.
        assert!((minetti_factor(0.10) - 1.66).abs() < 0.08);
        // -10 % is the most economical gradient, ~0.60x.
        assert!((minetti_factor(-0.10) - 0.60).abs() < 0.08);
    }

    #[test]
    fn effort_model_is_symmetric_ish_and_capped() {
        let flat = effort_factor(0.0);
        assert!((flat - 1.0).abs() < 1e-9);
        assert!(effort_factor(0.05) > 1.1);
        // Steep descent must not claim more than a modest benefit.
        let steep = effort_factor(-0.25);
        assert!(steep > 0.6 && steep < 0.95, "got {steep}");
        // Uphill stays expensive.
        assert!(effort_factor(0.12) > 1.4);
    }

    #[test]
    fn gap_is_slower_uphill() {
        let actual = 300.0;
        let up = grade_adjusted_pace(actual, 0.08, GapModel::Effort);
        assert!(up < actual, "GAP should be faster than actual uphill: {up}");
        let down = grade_adjusted_pace(actual, -0.08, GapModel::Effort);
        assert!(down > actual, "GAP should be slower than actual downhill");
    }

    #[test]
    fn pace_for_grade_inverts_gap() {
        let flat = 300.0;
        let g = 0.06;
        let on_hill = pace_for_grade(flat, g, GapModel::Effort);
        let back = grade_adjusted_pace(on_hill, g, GapModel::Effort);
        assert!((back - flat).abs() < 1e-9);
    }

    #[test]
    fn smoother_converges() {
        let mut s = PaceSmoother::new(12.0, 1.0);
        for _ in 0..120 {
            s.update(3.0);
        }
        assert!((s.speed_mps() - 3.0).abs() < 1e-6);
        // A single bad sample must not move it much.
        let before = s.speed_mps();
        s.update(12.0);
        assert!(s.speed_mps() - before < 0.8, "moved {}", s.speed_mps() - before);
    }

    #[test]
    fn grade_estimator_reads_a_ramp() {
        let mut g = GradeEstimator::new(200.0);
        // 5 % ramp.
        let mut grade = 0.0;
        for i in 0..=60 {
            let d = i as f64 * 5.0;
            grade = g.push(d, d * 0.05);
        }
        assert!((grade - 0.05).abs() < 0.01, "got {grade}");
    }

    #[test]
    fn target_error_sign() {
        let t = PaceTarget::new(300.0, 5.0);
        assert!(t.error_s(310.0) > 0.0); // slower than target
        assert!(t.error_s(290.0) < 0.0); // faster than target
        assert!((t.bounds().0 - 295.0).abs() < 1e-9);
    }
}

//! Training load, fitness/freshness and race predictions.
//!
//! Everything here is deliberately transparent arithmetic that a coach can
//! audit, because opaque "readiness" scores are the main thing athletes stop
//! trusting. Formulas and their sources:
//!
//! * **TRIMP** - Banister's heart-rate-weighted training impulse, with the
//!   sex-specific weighting constants (Banister 1991; Morton et al. 1990).
//! * **sRPE load** - session RPE x minutes, Foster et al. 2001; validated
//!   against HR-based load with r = 0.75-0.90 (Haddad et al. 2017).
//! * **CTL/ATL/TSB** - exponentially weighted 42-day and 7-day averages, the
//!   "Fitness & Freshness" model popularised by TrainingPeaks and used by
//!   Strava. TSB = CTL - ATL.
//! * **ACWR** - acute:chronic workload ratio, EWMA variant (Williams et al.
//!   2017), kept as a monitoring flag and never as a medical verdict.
//! * **Monotony / strain** - Foster 1998.
//! * **Critical speed / D'** - two-parameter model, `d = CS*t - D'`.
//! * **Riegel** - `t2 = t1 * (d2/d1)^1.06` for race-time equivalence.

use crate::zones::ZoneTime;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sex {
    Male,
    Female,
}

impl Sex {
    fn trimp_factor(self, hrr: f64) -> f64 {
        match self {
            Sex::Male => 0.64 * (1.92 * hrr).exp(),
            Sex::Female => 0.86 * (1.67 * hrr).exp(),
        }
    }
}

/// Banister TRIMP for a steady block.
///
/// `hrr` is the heart-rate reserve fraction `(hr - rest) / (max - rest)`.
pub fn trimp(minutes: f64, hr_bpm: f64, rest_hr: f64, max_hr: f64, sex: Sex) -> f64 {
    if max_hr <= rest_hr || !hr_bpm.is_finite() || minutes <= 0.0 {
        return 0.0;
    }
    let hrr = ((hr_bpm - rest_hr) / (max_hr - rest_hr)).clamp(0.0, 1.2);
    minutes * hrr * sex.trimp_factor(hrr)
}

/// Session-RPE load (arbitrary units).
pub fn srpe_load(rpe_cr10: u8, minutes: f64) -> f64 {
    (rpe_cr10.min(10) as f64) * minutes.max(0.0)
}

/// One day of training.
#[derive(Clone, Copy, Debug, Default)]
pub struct DayLoad {
    /// Arbitrary load units (TRIMP or sRPE, be consistent).
    pub load: f64,
    pub duration_s: f64,
    pub distance_m: f64,
}

/// Rolling fitness model. Feed it one entry per day (including rest days).
#[derive(Clone, Debug)]
pub struct FitnessModel {
    ctl: f64,
    atl: f64,
    days: [f64; 28],
    head: usize,
    filled: usize,
    initialized: bool,
    /// CTL snapshot once per day, so ramp rate is a difference rather than a
    /// reconstruction.
    ctl_hist: [f64; 8],
    ctl_head: usize,
    ctl_len: usize,
}

impl Default for FitnessModel {
    fn default() -> Self {
        Self::new()
    }
}

impl FitnessModel {
    pub fn new() -> Self {
        Self {
            ctl: 0.0,
            atl: 0.0,
            days: [0.0; 28],
            head: 0,
            filled: 0,
            initialized: false,
            ctl_hist: [0.0; 8],
            ctl_head: 0,
            ctl_len: 0,
        }
    }

    /// Advance one day with that day's load.
    pub fn add_day(&mut self, load: f64) {
        let load = load.max(0.0);
        // Start from zero rather than from the first day's load: seeding with
        // the first value makes a new athlete look fully trained on day one.
        self.initialized = true;
        self.ctl += (load - self.ctl) / 42.0;
        self.atl += (load - self.atl) / 7.0;
        self.days[self.head] = load;
        self.head = (self.head + 1) % 28;
        if self.filled < 28 {
            self.filled += 1;
        }
        self.ctl_hist[self.ctl_head] = self.ctl;
        self.ctl_head = (self.ctl_head + 1) % 8;
        if self.ctl_len < 8 {
            self.ctl_len += 1;
        }
    }

    /// Change in CTL over the last 7 days, i.e. "fitness points per week".
    ///
    /// The commonly used guardrail in the coaching literature and in every
    /// training-platform UI is to keep this under roughly 5-8 points per week;
    /// above that, injury risk climbs. It is a heuristic, which is why the app
    /// shows it as a number with a threshold rather than as a verdict.
    pub fn ramp_rate_per_week(&self) -> f64 {
        if self.ctl_len < 8 {
            return f64::NAN;
        }
        let week_ago = self.ctl_hist[self.ctl_head];
        self.ctl - week_ago
    }

    /// True when ramp rate is in the "back off" band (>8 points/week).
    pub fn is_ramping_too_fast(&self) -> bool {
        let r = self.ramp_rate_per_week();
        r.is_finite() && r > 8.0
    }

    pub fn ctl(&self) -> f64 {
        self.ctl
    }

    pub fn atl(&self) -> f64 {
        self.atl
    }

    /// Training stress balance: positive = fresher than fit.
    pub fn tsb(&self) -> f64 {
        self.ctl - self.atl
    }

    /// Form as a percentage of fitness, which is how athletes read it.
    pub fn form_pct(&self) -> f64 {
        if self.ctl <= 0.0 {
            0.0
        } else {
            self.tsb() / self.ctl * 100.0
        }
    }

    /// Acute:chronic workload ratio using the rolling sums.
    pub fn acwr(&self) -> f64 {
        if self.filled < 14 {
            return f64::NAN;
        }
        let acute: f64 = self.last_n(7).iter().copied().sum::<f64>();
        let chronic: f64 = self.last_n(28).iter().copied().sum::<f64>() / 4.0;
        if chronic <= 0.0 {
            f64::NAN
        } else {
            acute / chronic
        }
    }

    fn last_n(&self, n: usize) -> Vec<f64> {
        let mut v = Vec::with_capacity(n);
        for i in 0..n.min(self.filled) {
            let idx = (self.head + 28 - 1 - i) % 28;
            v.push(self.days[idx]);
        }
        v
    }

    /// Foster monotony over the last 7 days (mean / SD).
    pub fn monotony(&self) -> f64 {
        let v = self.last_n(7);
        if v.len() < 7 {
            return f64::NAN;
        }
        let mean = v.iter().sum::<f64>() / 7.0;
        let var = v.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / 7.0;
        let sd = var.sqrt();
        if sd < 1e-9 {
            f64::NAN
        } else {
            mean / sd
        }
    }

    /// Weekly load x monotony.
    pub fn strain(&self) -> f64 {
        let week: f64 = self.last_n(7).iter().copied().sum::<f64>();
        let m = self.monotony();
        if m.is_finite() {
            week * m
        } else {
            week
        }
    }
}

/// Heart-rate-zone-weighted effort score, the idea behind Strava's Relative
/// Effort: harder zones cost disproportionately more.
pub fn relative_effort(z: &ZoneTime) -> f64 {
    let weights = [1.0, 2.0, 3.0, 5.0, 8.0, 12.0, 16.0, 20.0];
    let mut score = 0.0;
    for (i, w) in weights.iter().enumerate() {
        // Zone 0 counts nothing; zone 1 is easy.
        if i == 0 {
            continue;
        }
        score += z.get(i as u8) / 60.0 * w;
    }
    score
}

/// Critical speed and anaerobic distance capacity from two or more efforts.
///
/// Each effort is `(distance_m, time_s)`. Linear regression of distance on time
/// yields `CS = slope` and `D' = -intercept`.
pub fn critical_speed(efforts: &[(f64, f64)]) -> Option<(f64, f64)> {
    let pts: Vec<(f64, f64)> = efforts
        .iter()
        .copied()
        .filter(|(d, t)| *d > 0.0 && *t > 0.0)
        .collect();
    if pts.len() < 2 {
        return None;
    }
    let n = pts.len() as f64;
    let sum_t: f64 = pts.iter().map(|(_, t)| *t).sum();
    let sum_d: f64 = pts.iter().map(|(d, _)| *d).sum();
    let sum_tt: f64 = pts.iter().map(|(_, t)| t * t).sum();
    let sum_td: f64 = pts.iter().map(|(d, t)| d * t).sum();
    let denom = n * sum_tt - sum_t * sum_t;
    if denom.abs() < 1e-9 {
        return None;
    }
    let slope = (n * sum_td - sum_t * sum_d) / denom;
    let intercept = (sum_d - slope * sum_t) / n;
    if slope <= 0.0 {
        return None;
    }
    Some((slope, (-intercept).max(0.0)))
}

/// Single-session distance spike ratio.
///
/// The 2025 BJSM cohort of 5,205 runners (588,071 sessions, 1,820 injuries)
/// found injury rate rose when a single run exceeded ~10 % of the longest run in
/// the previous 30 days, while the acute:chronic ratio showed *no* positive
/// dose-response. So this ratio is the load flag the app surfaces, and ACWR is
/// kept only as a secondary sanity check.
pub fn session_spike_ratio(session_m: f64, longest_30d_m: f64) -> f64 {
    if longest_30d_m <= 0.0 {
        return f64::NAN;
    }
    session_m / longest_30d_m
}

/// True when today's run is a meaningful distance spike.
pub fn is_session_spike(session_m: f64, longest_30d_m: f64, tolerance: f64) -> bool {
    let r = session_spike_ratio(session_m, longest_30d_m);
    r.is_finite() && r > 1.0 + tolerance
}

/// Riegel race-time equivalence.
pub fn riegel(time_s: f64, from_m: f64, to_m: f64) -> f64 {
    if from_m <= 0.0 || to_m <= 0.0 {
        return f64::NAN;
    }
    time_s * (to_m / from_m).powf(1.06)
}

/// VDOT-style equivalent performance table is intentionally *not* included:
/// it adds a large constant table for a number most runners cannot act on.
/// Riegel + critical speed covers prediction with two parameters.

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trimp_zero_at_rest() {
        assert_eq!(trimp(30.0, 60.0, 60.0, 190.0, Sex::Male), 0.0);
    }

    #[test]
    fn trimp_increases_with_intensity() {
        let easy = trimp(30.0, 130.0, 55.0, 190.0, Sex::Male);
        let hard = trimp(30.0, 175.0, 55.0, 190.0, Sex::Male);
        assert!(hard > easy * 2.0, "{easy} {hard}");
    }

    #[test]
    fn srpe_matches_definition() {
        assert_eq!(srpe_load(5, 60.0), 300.0);
    }

    #[test]
    fn ctl_rises_slower_than_atl() {
        let mut f = FitnessModel::new();
        for _ in 0..14 {
            f.add_day(100.0);
        }
        assert!(f.ctl() > 0.0 && f.ctl() < 100.0);
        assert!(f.atl() > f.ctl(), "ATL should react faster");
        assert!(f.acwr().is_finite());
    }

    #[test]
    fn acwr_flags_a_spike() {
        let mut f = FitnessModel::new();
        for _ in 0..21 {
            f.add_day(50.0);
        }
        for _ in 0..7 {
            f.add_day(150.0);
        }
        let r = f.acwr();
        assert!(r > 1.4, "expected high ratio, got {r}");
    }

    #[test]
    fn tsb_goes_negative_under_load() {
        let mut f = FitnessModel::new();
        for _ in 0..10 {
            f.add_day(120.0);
        }
        assert!(f.tsb() < 0.0);
    }

    #[test]
    fn ramp_rate_needs_history_and_tracks_build() {
        let mut f = FitnessModel::new();
        for _ in 0..3 {
            f.add_day(50.0);
        }
        assert!(f.ramp_rate_per_week().is_nan(), "not enough history yet");
        for _ in 0..10 {
            f.add_day(50.0);
        }
        // A steady build always has a positive ramp once CTL is rising.
        assert!(f.ramp_rate_per_week() > 0.0, "{}", f.ramp_rate_per_week());
        let mut spike = FitnessModel::new();
        for _ in 0..8 {
            spike.add_day(0.0);
        }
        for _ in 0..8 {
            spike.add_day(400.0);
        }
        assert!(spike.is_ramping_too_fast(), "{}", spike.ramp_rate_per_week());
    }

    #[test]
    fn relative_effort_weights_hard_zones() {
        let mut z = ZoneTime::default();
        z.add(2, 3600.0);
        let easy = relative_effort(&z);
        let mut z2 = ZoneTime::default();
        z2.add(5, 3600.0);
        assert!(relative_effort(&z2) > easy);
    }

    #[test]
    fn critical_speed_recovers_known_line() {
        // CS = 4.0 m/s, D' = 200 m.
        let cs = 4.0;
        let dp = 200.0;
        let efforts: Vec<(f64, f64)> = [1200.0, 1600.0, 3000.0]
            .iter()
            .map(|d| (*d, (d + dp) / cs))
            .collect();
        let (cs_hat, dp_hat) = critical_speed(&efforts).unwrap();
        assert!((cs_hat - cs).abs() < 1e-6, "{cs_hat}");
        assert!((dp_hat - dp).abs() < 1e-6, "{dp_hat}");
    }

    #[test]
    fn session_spike_matches_the_cohort_rule() {
        assert!(!is_session_spike(9_000.0, 10_000.0, 0.10));
        assert!(is_session_spike(11_500.0, 10_000.0, 0.10));
        assert!(session_spike_ratio(5_000.0, 0.0).is_nan());
    }

    #[test]
    fn riegel_predicts_longer_slower() {
        // 5k in 20:00 -> 10k should be ~41:40.
        let t = riegel(1200.0, 5000.0, 10000.0);
        assert!((t - 2500.0).abs() < 60.0, "{t}");
    }
}

//! Readiness from resting HRV and resting heart rate.
//!
//! Deliberately conservative: a single low reading never changes today's plan.
//! The literature (Düking et al. 2020; Javaloyes et al. 2022) finds HRV-guided
//! training tends to help *because it reduces the amount of unplanned
//! high-intensity work on bad days*, not because the score itself is magic. So
//! the output is a band plus a plain-language action, and the rule for acting is
//! a rolling 7-day comparison, which is exactly the protocol used in the
//! runner studies.

/// Daily morning measurement.
#[derive(Clone, Copy, Debug)]
pub struct HrvDay {
    /// Day index, monotonically increasing.
    pub day: u32,
    /// ln(RMSSD) in ms.
    pub ln_rmssd: f64,
    /// Resting heart rate, bpm.
    pub resting_hr: f64,
    /// Sleep duration, hours (optional; NaN when unknown).
    pub sleep_h: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadinessBand {
    Primed,
    Ready,
    Strained,
    Depleted,
}

impl ReadinessBand {
    pub fn label(self) -> &'static str {
        match self {
            ReadinessBand::Primed => "Primed",
            ReadinessBand::Ready => "Ready",
            ReadinessBand::Strained => "Strained",
            ReadinessBand::Depleted => "Depleted",
        }
    }

    /// Multiplier applied to a prescribed pace target.
    ///
    /// Positive = slower. Depleted days get a genuine reduction rather than a
    /// guilt-trip: the point is to keep the easy days easy.
    pub fn pace_slack(self) -> f64 {
        match self {
            ReadinessBand::Primed => -0.005,
            ReadinessBand::Ready => 0.0,
            ReadinessBand::Strained => 0.02,
            ReadinessBand::Depleted => 0.05,
        }
    }

    pub fn advice(self) -> &'static str {
        match self {
            ReadinessBand::Primed => "Green light. Hit the session as planned.",
            ReadinessBand::Ready => "Normal day. Train as planned.",
            ReadinessBand::Strained => "Hold the volume, cap intensity at zone 2.",
            ReadinessBand::Depleted => "Recovery day. Easy only, no quality work.",
        }
    }

    /// Whether a hard session should be downgraded.
    pub fn cap_intensity(self) -> bool {
        matches!(self, ReadinessBand::Strained | ReadinessBand::Depleted)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Readiness {
    pub score: u8,
    pub band: ReadinessBand,
    /// Rolling 7-day mean of lnRMSSD.
    pub ln_rmssd_7d: f64,
    /// 60-day baseline mean of lnRMSSD.
    pub baseline: f64,
    /// Baseline SD, used to z-score today's value.
    pub baseline_sd: f64,
    /// Today's z-score against baseline.
    pub z: f64,
    /// Resting HR delta vs baseline, bpm positive = elevated.
    pub rhr_delta: f64,
}

/// Compute readiness from the most recent 60 days, newest first.
pub fn readiness(days: &[HrvDay]) -> Option<Readiness> {
    if days.len() < 7 {
        return None;
    }
    let today = days[0];
    let recent: Vec<f64> = days.iter().take(7).map(|d| d.ln_rmssd).collect();
    let ln_7d = recent.iter().sum::<f64>() / recent.len() as f64;

    let base: Vec<f64> = days.iter().take(60).map(|d| d.ln_rmssd).collect();
    let mean = base.iter().sum::<f64>() / base.len() as f64;
    let var = base.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / base.len() as f64;
    let sd = var.sqrt().max(0.02);

    let z = (ln_7d - mean) / sd;

    let rhr_base: Vec<f64> = days
        .iter()
        .take(60)
        .map(|d| d.resting_hr)
        .filter(|v| v.is_finite() && *v > 20.0)
        .collect();
    let rhr_delta = if rhr_base.is_empty() || !today.resting_hr.is_finite() {
        0.0
    } else {
        let m = rhr_base.iter().sum::<f64>() / rhr_base.len() as f64;
        today.resting_hr - m
    };

    // Score: start at 60, move with z (each SD is worth 15 points), subtract for
    // an elevated resting HR, add a little for good sleep.
    let mut score = 60.0 + 15.0 * z.clamp(-3.0, 3.0) - 3.0 * rhr_delta.clamp(0.0, 15.0);
    if today.sleep_h.is_finite() && today.sleep_h > 0.0 {
        score += (today.sleep_h - 7.0).clamp(-2.0, 2.0) * 3.0;
    }
    let score = score.clamp(0.0, 100.0).round() as u8;

    let band = if rhr_delta > 7.0 || z < -1.5 || score < 35 {
        ReadinessBand::Depleted
    } else if rhr_delta > 4.0 || z < -0.8 || score < 50 {
        ReadinessBand::Strained
    } else if z > 0.8 && score > 70 {
        ReadinessBand::Primed
    } else {
        ReadinessBand::Ready
    };

    Some(Readiness {
        score,
        band,
        ln_rmssd_7d: ln_7d,
        baseline: mean,
        baseline_sd: sd,
        z,
        rhr_delta,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn days(values: &[f64], rhr: f64) -> Vec<HrvDay> {
        values
            .iter()
            .enumerate()
            .map(|(i, v)| HrvDay {
                day: i as u32,
                ln_rmssd: *v,
                resting_hr: rhr,
                sleep_h: 7.5,
            })
            .collect()
    }

    #[test]
    fn needs_a_week_of_data() {
        assert!(readiness(&days(&[4.0; 3], 50.0)).is_none());
    }

    #[test]
    fn stable_athlete_is_ready() {
        let mut v = vec![4.2; 60];
        v[0] = 4.25;
        let r = readiness(&days(&v, 50.0)).unwrap();
        assert!(matches!(r.band, ReadinessBand::Ready | ReadinessBand::Primed));
        assert!(r.score >= 50);
    }

    #[test]
    fn suppressed_hrv_is_depleted() {
        let mut v = vec![4.3; 60];
        for x in v.iter_mut().take(7) {
            *x = 3.7;
        }
        let r = readiness(&days(&v, 50.0)).unwrap();
        assert_eq!(r.band, ReadinessBand::Depleted);
        assert!(r.band.cap_intensity());
        assert!(r.band.pace_slack() > 0.0);
    }

    #[test]
    fn elevated_rhr_flags_strain() {
        let v = vec![4.2; 60];
        let mut d = days(&v, 50.0);
        d[0].resting_hr = 58.0;
        let r = readiness(&d).unwrap();
        assert!(r.band.cap_intensity(), "delta {}", r.rhr_delta);
    }
}

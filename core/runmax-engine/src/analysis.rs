//! Post-run analysis that a phone can do alone: best efforts, estimated power,
//! a power curve, zone distribution and MET calories.
//!
//! This is the block of features most apps put behind a subscription. It is all
//! arithmetic on samples the recorder already stored, so there is no reason to
//! hide it. Every estimator here is labelled `est` in the UI when it comes from
//! a model instead of a sensor.

use crate::record::Sample;
use crate::sport::{self, Family, Sport};
use crate::workout::{StepKind, StepResult, StepTarget, Workout};

/// One best effort: the fastest time over a standard distance inside an
/// activity.
#[derive(Clone, Copy, Debug)]
pub struct BestEffort {
    pub name: &'static str,
    pub distance_m: f64,
    /// Seconds.
    pub time_s: f64,
}

impl BestEffort {
    pub fn pace_s_per_km(&self) -> f64 {
        if self.distance_m > 0.0 && self.time_s > 0.0 {
            self.time_s / (self.distance_m / 1000.0)
        } else {
            f64::NAN
        }
    }
}

/// Best effort for each standard distance of the sport.
///
/// Two pointers over the cumulative distance: for every window `i..j` that is
/// exactly the target long, the time is `t[j] - t[i]`. That is O(n) per
/// distance and needs no per-second resampling, which matters on a 4-hour ride.
/// Distances the activity never covered are omitted rather than reported as
/// zero, because a zero time is a wrong PR.
pub fn best_efforts(samples: &[Sample], sp: &Sport) -> Vec<BestEffort> {
    let mut out = Vec::new();
    if samples.len() < 2 {
        return out;
    }
    for (dist, name) in sport::best_effort_distances(sp) {
        let mut best = f64::INFINITY;
        for j in 1..samples.len() {
            let target_start = samples[j].dist_m - *dist;
            if target_start < samples[0].dist_m {
                continue;
            }
            // First sample at or after the point where the window starts.
            let idx = samples[..j].partition_point(|s| s.dist_m < target_start);
            if idx == 0 || idx >= samples.len() {
                continue;
            }
            let (a, b) = (idx - 1, idx);
            let seg = samples[b].dist_m - samples[a].dist_m;
            let frac = if seg > 1e-6 {
                ((target_start - samples[a].dist_m) / seg).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let t_start = samples[a].t_ms as f64
                + frac * (samples[b].t_ms - samples[a].t_ms) as f64;
            let dt = (samples[j].t_ms as f64 - t_start) / 1000.0;
            if dt > 0.0 && dt < best {
                best = dt;
            }
        }
        if best.is_finite() {
            out.push(BestEffort {
                name,
                distance_m: *dist,
                time_s: best,
            });
        }
    }
    out
}

/// Power durations reported in the curve, in seconds.
pub const CURVE_DURATIONS: [f64; 10] =
    [1.0, 5.0, 15.0, 30.0, 60.0, 120.0, 300.0, 600.0, 1200.0, 3600.0];

/// Mechanical power for running, in watts.
///
/// Metabolic cost comes from the Minetti polynomial (`pace.rs`) at the sample's
/// grade; the part that reaches the ground is about 31 % of it, which is the
/// efficiency that puts a 70 kg runner at 5:00/km near 270 W, the range a
/// running power meter reports. It is a model, not a measurement, and the UI
/// says `est`.
pub fn running_power_w(speed_mps: f64, grade: f64, mass_kg: f64) -> f64 {
    if !speed_mps.is_finite() || speed_mps <= 0.0 || mass_kg <= 0.0 {
        return 0.0;
    }
    let cost = crate::pace::minetti_cost(grade);
    cost * speed_mps * mass_kg * EFFICIENCY
}

const EFFICIENCY: f64 = 0.31;

/// Cycling power from the road-load equation.
///
/// `P = v * (Crr*m*g + m*g*grade) + 0.5*rho*CdA*v^3`. Defaults are a road
/// position (CdA 0.32 m²) and asphalt tyres (Crr 0.005); the drag term is the
/// reason a headwind or a fast descent changes power so much.
pub fn cycling_power_w(speed_mps: f64, grade: f64, mass_kg: f64, cda: f64, crr: f64) -> f64 {
    if !speed_mps.is_finite() || speed_mps <= 0.0 || mass_kg <= 0.0 {
        return 0.0;
    }
    const RHO: f64 = 1.225;
    const G: f64 = 9.80665;
    let roll = crr * mass_kg * G;
    let climb = mass_kg * G * grade;
    (speed_mps * (roll + climb)) + 0.5 * RHO * cda * speed_mps.powi(3)
}

/// Best power for each curve duration, in watts.
///
/// `Sample` has no power field, so every value comes from the sport model:
/// Minetti for running, the road-load equation for cycling. A 1 s value from a
/// model is meaningless, so the 1 s entry is reported as zero and the usable
/// curve starts at 5 s.
pub fn power_curve(samples: &[Sample], sp: &Sport, mass_kg: f64) -> Vec<(f64, f64)> {
    let mut out = Vec::with_capacity(CURVE_DURATIONS.len());
    if samples.len() < 3 || !sp.power {
        return out;
    }
    let n = samples.len();
    let watt = |s: &Sample| -> f64 {
        if s.speed_mps <= 0.0 {
            0.0
        } else {
            match sp.family {
                Family::Cycle => cycling_power_w(s.speed_mps, s.grade, mass_kg, 0.32, 0.005),
                Family::Run => running_power_w(s.speed_mps, s.grade, mass_kg),
                _ => 0.0,
            }
        }
    };
    let w: Vec<f64> = samples.iter().map(watt).collect();
    for d in CURVE_DURATIONS {
        if d < 5.0 {
            out.push((d, 0.0));
            continue;
        }
        let win = (d as usize).max(1).min(n);
        if win >= n {
            out.push((d, 0.0));
            continue;
        }
        let mut sum: f64 = w[..win].iter().sum();
        let mut best = sum / win as f64;
        for i in win..n {
            sum += w[i] - w[i - win];
            let avg = sum / win as f64;
            if avg > best {
                best = avg;
            }
        }
        out.push((d, best));
    }
    out
}

/// Functional threshold power estimate: 95 % of the best 20 min power.
pub fn ftp_from_curve(curve: &[(f64, f64)]) -> f64 {
    for (d, w) in curve {
        if (*d - 1200.0).abs() < 0.5 {
            return w * 0.95;
        }
    }
    0.0
}

/// How a structured workout went: work steps that hit their pace band.
#[derive(Clone, Copy, Debug, Default)]
pub struct WorkoutReport {
    pub work_steps: usize,
    pub on_target: usize,
    pub compliance_pct: f64,
}

/// Compare each completed work step with its pace band.
///
/// Only steps with a pace target can be scored: an HR or RPE step has no pace
/// band to miss. A step shorter than 50 m or 20 s is too short for an average
/// pace to mean anything, so it is skipped rather than counted as a miss.
pub fn workout_compliance(w: &Workout, results: &[StepResult]) -> WorkoutReport {
    let mut report = WorkoutReport::default();
    for r in results {
        let Some(step) = w.get(r.index) else { continue };
        if step.kind != StepKind::Work || r.time_s < 20.0 || r.distance_m < 50.0 {
            continue;
        }
        if let StepTarget::Pace(t) = step.target {
            report.work_steps += 1;
            let pace = r.time_s / (r.distance_m / 1000.0);
            if (pace - t.pace_s_per_km).abs() <= t.tolerance_s.max(8.0) {
                report.on_target += 1;
            }
        }
    }
    if report.work_steps > 0 {
        report.compliance_pct = 100.0 * report.on_target as f64 / report.work_steps as f64;
    }
    report
}

/// Calories from MET, the ACSM form: `kcal = MET * 3.5 * kg / 200 * minutes`.
///
/// With a heart-rate strap the caller can scale MET by the observed effort;
/// without one this is the honest estimate every phone health app uses.
pub fn met_calories(met: f64, weight_kg: f64, seconds: f64) -> f64 {
    if met <= 0.0 || weight_kg <= 0.0 || seconds <= 0.0 {
        return 0.0;
    }
    met * 3.5 * weight_kg / 200.0 * (seconds / 60.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::record::Sample;

    fn track(speed: f64, n: usize) -> Vec<Sample> {
        (0..n)
            .map(|i| Sample {
                t_ms: i as i64 * 1000,
                lat: 0.0,
                lon: 0.0,
                alt_m: 0.0,
                speed_mps: speed,
                hr_bpm: f64::NAN,
                cadence_spm: f64::NAN,
                dist_m: i as f64 * speed,
                grade: 0.0,
            })
            .collect()
    }

    #[test]
    fn best_effort_one_km_matches_uniform_pace() {
        // 4 m/s for 400 s = 1600 m; 1 km must be 250 s.
        let s = track(4.0, 401);
        let run = sport::parse("Run");
        let be = best_efforts(&s, &run);
        let one_k = be.iter().find(|b| b.name == "1 km").unwrap();
        assert!((one_k.time_s - 250.0).abs() < 2.0, "{}", one_k.time_s);
        assert!(be.iter().any(|b| b.name == "400 m"));
        assert!(!be.iter().any(|b| b.name == "5 km"));
    }

    #[test]
    fn best_effort_finds_the_fast_part() {
        let mut s = track(3.0, 700);
        // Speed up in the middle 200 s.
        for i in 200..400 {
            s[i].speed_mps = 5.0;
            s[i].dist_m = s[i - 1].dist_m + 5.0;
        }
        for i in 401..s.len() {
            s[i].dist_m = s[i - 1].dist_m + 3.0;
        }
        let run = sport::parse("Run");
        let be = best_efforts(&s, &run);
        let km = be.iter().find(|b| b.name == "1 km").unwrap();
        assert!(km.time_s < 240.0, "{}", km.time_s);
    }

    #[test]
    fn running_power_is_in_the_expected_range() {
        // 70 kg at 3.33 m/s on the flat should be ~250-300 W.
        let p = running_power_w(3.333, 0.0, 70.0);
        assert!(p > 230.0 && p < 320.0, "{p}");
        assert!(running_power_w(3.333, 0.05, 70.0) > p);
    }

    #[test]
    fn cycling_power_matches_a_known_ride() {
        // 10 m/s (36 km/h), 75 kg, flat: about 220-260 W.
        let p = cycling_power_w(10.0, 0.0, 75.0, 0.32, 0.005);
        assert!(p > 200.0 && p < 280.0, "{p}");
        assert!(cycling_power_w(10.0, 0.06, 75.0, 0.32, 0.005) > p + 300.0);
    }

    #[test]
    fn power_curve_finds_the_best_window() {
        let mut s = track(3.0, 600);
        for i in 100..160 {
            s[i].speed_mps = 6.0;
        }
        let run = sport::parse("Run");
        let c = power_curve(&s, &run, 70.0);
        assert_eq!(c.len(), CURVE_DURATIONS.len());
        let one_min = c.iter().find(|(d, _)| (*d - 60.0).abs() < 0.5).unwrap().1;
        let twenty_min = c.iter().find(|(d, _)| (*d - 1200.0).abs() < 0.5).unwrap().1;
        assert!(one_min > twenty_min);
        // A 10-minute activity cannot produce a 20-minute best, so FTP stays 0.
        assert_eq!(ftp_from_curve(&c), 0.0);
        let long = track(3.0, 1300);
        let c2 = power_curve(&long, &run, 70.0);
        assert!(ftp_from_curve(&c2) > 0.0);
    }

    #[test]
    fn workout_compliance_counts_pace_steps() {
        use crate::pace::PaceTarget;
        use crate::workout::Step;
        let mut w = Workout::new("test");
        w.push(Step::work(
            StepTarget::Pace(PaceTarget::new(300.0, 6.0)),
            crate::workout::StepDuration::Distance(1000.0),
            "1 km rep",
        ));
        w.push(Step::work(
            StepTarget::Pace(PaceTarget::new(300.0, 6.0)),
            crate::workout::StepDuration::Distance(1000.0),
            "1 km rep",
        ));
        let results = [
            StepResult { index: 0, time_s: 302.0, distance_m: 1000.0 },
            StepResult { index: 1, time_s: 340.0, distance_m: 1000.0 },
        ];
        let r = workout_compliance(&w, &results);
        assert_eq!(r.work_steps, 2);
        assert_eq!(r.on_target, 1);
        assert!((r.compliance_pct - 50.0).abs() < 1e-9);
        // A short step is not scored either way.
        let short = [StepResult { index: 0, time_s: 3.0, distance_m: 10.0 }];
        assert_eq!(workout_compliance(&w, &short).work_steps, 0);
    }

    #[test]
    fn met_calories_match_the_equation() {
        // 10 MET, 70 kg, 60 min = 735 kcal.
        let k = met_calories(10.0, 70.0, 3600.0);
        assert!((k - 735.0).abs() < 1.0, "{k}");
        assert_eq!(met_calories(0.0, 70.0, 3600.0), 0.0);
    }

}

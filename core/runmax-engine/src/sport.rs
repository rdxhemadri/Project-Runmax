//! Sport types and what each one changes.
//!
//! A recorder that only knows "run" gets every other activity wrong: a ride is
//! shown in km/h, not min/km; a swim is shown per 100 m; grade-adjusted pace is
//! meaningless on a rowing machine; a strength session has no pace and no
//! distance at all. This module is the table that fixes those decisions in one
//! place, so the HUD, the summary and the analytics cannot disagree.
//!
//! Keys use the common activity vocabulary (Run, Ride, Swim, ...) which is also
//! what GPX `<type>` and most export tools understand, so an exported file opens
//! in the right sport elsewhere.

/// How the speed of a sport is shown to a human.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Metric {
    /// min per km (running, walking, hiking).
    Pace,
    /// min per 100 m (swimming).
    SwimPace,
    /// km/h (cycling, skating, paddling, skiing).
    Speed,
    /// No speed display at all (strength, yoga).
    None,
}

/// Coarse family, used for calorie and best-effort tables.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    Run,
    Cycle,
    Swim,
    Paddle,
    Ski,
    Strength,
    Other,
}

#[derive(Clone, Copy, Debug)]
pub struct Sport {
    /// Canonical key, e.g. `TrailRun`.
    pub key: &'static str,
    /// Short label for the picker.
    pub label: &'static str,
    pub family: Family,
    pub metric: Metric,
    /// Grade-adjusted pace is meaningful (ground sports with hills).
    pub gap: bool,
    /// Power is meaningful, measured or estimated.
    pub power: bool,
    /// Cadence (steps or revolutions per minute) is meaningful.
    pub cadence: bool,
    /// Typical MET at a moderate effort, from the Compendium of Physical
    /// Activities (Ainsworth et al. 2011). Used for calories when no HR strap
    /// is present.
    pub met: f64,
}

const fn s(
    key: &'static str,
    label: &'static str,
    family: Family,
    metric: Metric,
    gap: bool,
    power: bool,
    cadence: bool,
    met: f64,
) -> Sport {
    Sport {
        key,
        label,
        family,
        metric,
        gap,
        power,
        cadence,
        met,
    }
}

use Family::{Cycle, Other, Paddle, Run, Ski, Strength, Swim};
use Metric::{None as NoMetric, Pace, Speed, SwimPace};

/// The supported sports, in picker order: the ones most people record first.
pub const SPORTS: &[Sport] = &[
    s("Run", "Run", Run, Pace, true, true, true, 9.8),
    s("TrailRun", "Trail run", Run, Pace, true, true, true, 9.0),
    s("VirtualRun", "Virtual run", Run, Pace, false, true, true, 8.3),
    s("Ride", "Ride", Cycle, Speed, true, true, true, 7.5),
    s("VirtualRide", "Virtual ride", Cycle, Speed, false, true, true, 7.0),
    s("EBikeRide", "E-bike ride", Cycle, Speed, true, false, true, 4.0),
    s("EMountainBikeRide", "E-MTB ride", Cycle, Speed, true, false, true, 5.0),
    s("MountainBikeRide", "Mountain bike", Cycle, Speed, true, true, true, 8.5),
    s("GravelRide", "Gravel ride", Cycle, Speed, true, true, true, 8.0),
    s("Swim", "Swim", Swim, SwimPace, false, false, false, 7.0),
    s("Walk", "Walk", Run, Pace, true, false, false, 3.5),
    s("Hike", "Hike", Run, Pace, true, false, false, 6.0),
    s("Rowing", "Rowing", Paddle, Speed, false, true, false, 7.0),
    s("Kayaking", "Kayaking", Paddle, Speed, false, false, false, 5.0),
    s("Canoeing", "Canoeing", Paddle, Speed, false, false, false, 4.0),
    s("StandUpPaddling", "Stand-up paddle", Paddle, Speed, false, false, false, 6.0),
    s("AlpineSki", "Alpine ski", Ski, Speed, false, false, false, 6.0),
    s("BackcountrySki", "Backcountry ski", Ski, Speed, true, false, false, 8.0),
    s("NordicSki", "Nordic ski", Ski, Speed, true, false, false, 9.0),
    s("Snowboard", "Snowboard", Ski, Speed, false, false, false, 5.5),
    s("IceSkate", "Ice skate", Ski, Speed, false, false, false, 7.0),
    s("InlineSkate", "Inline skate", Ski, Speed, false, false, false, 7.5),
    s("RollerSki", "Roller ski", Ski, Speed, true, false, false, 9.0),
    s("Skateboard", "Skateboard", Other, Speed, false, false, false, 5.0),
    s("Windsurf", "Windsurf", Other, Speed, false, false, false, 5.0),
    s("Kitesurf", "Kitesurf", Other, Speed, false, false, false, 5.0),
    s("Surfing", "Surfing", Other, Speed, false, false, false, 3.0),
    s("Sail", "Sail", Other, Speed, false, false, false, 3.0),
    s("Golf", "Golf", Other, Pace, false, false, false, 4.3),
    s("Soccer", "Soccer", Other, NoMetric, false, false, false, 7.0),
    s("Tennis", "Tennis", Other, NoMetric, false, false, false, 7.3),
    s("Badminton", "Badminton", Other, NoMetric, false, false, false, 5.5),
    s("Squash", "Squash", Other, NoMetric, false, false, false, 7.3),
    s("Pickleball", "Pickleball", Other, NoMetric, false, false, false, 4.8),
    s("Racquetball", "Racquetball", Other, NoMetric, false, false, false, 7.0),
    s("TableTennis", "Table tennis", Other, NoMetric, false, false, false, 4.0),
    s("WeightTraining", "Weight training", Strength, NoMetric, false, false, false, 3.5),
    s("Crossfit", "CrossFit", Strength, NoMetric, false, false, false, 8.0),
    s("HighIntensityIntervalTraining", "HIIT", Strength, NoMetric, false, false, false, 8.0),
    s("Workout", "Workout", Strength, NoMetric, false, false, false, 4.5),
    s("Yoga", "Yoga", Strength, NoMetric, false, false, false, 2.5),
    s("Pilates", "Pilates", Strength, NoMetric, false, false, false, 3.0),
    s("Elliptical", "Elliptical", Strength, NoMetric, false, false, false, 5.0),
    s("StairStepper", "Stair stepper", Strength, NoMetric, false, false, false, 9.0),
    s("RockClimbing", "Rock climbing", Strength, NoMetric, false, false, false, 6.0),
    s("Wheelchair", "Wheelchair", Run, Pace, true, false, false, 5.0),
    s("Handcycle", "Handcycle", Cycle, Speed, true, true, true, 6.0),
    s("Velomobile", "Velomobile", Cycle, Speed, true, false, true, 5.0),
];

/// The default sport.
pub const RUN: Sport = SPORTS[0];

/// Look up a sport by key or by a friendly alias. Case-insensitive, ignores
/// spaces/underscores so `trail run`, `trailrun` and `TrailRun` all work.
pub fn parse(name: &str) -> Sport {
    let mut norm = String::with_capacity(name.len());
    for c in name.trim().chars() {
        if c.is_ascii_alphanumeric() {
            norm.push(c.to_ascii_lowercase());
        }
    }
    if let Some(sp) = SPORTS.iter().find(|s| {
        let mut k = String::with_capacity(s.key.len());
        for c in s.key.chars() {
            if c.is_ascii_alphanumeric() {
                k.push(c.to_ascii_lowercase());
            }
        }
        k == norm
    }) {
        return *sp;
    }
    let key = match norm.as_str() {
        "run" | "running" | "jog" => "Run",
        "trail" | "trailrunning" => "TrailRun",
        "treadmill" | "indoorrun" => "VirtualRun",
        "bike" | "cycling" | "bicycle" | "roadbike" => "Ride",
        "indoorride" | "trainer" | "zwift" => "VirtualRide",
        "ebike" | "electricbike" | "emtb" => "EBikeRide",
        "mtb" | "mountainbiking" => "MountainBikeRide",
        "gravel" => "GravelRide",
        "swim" | "swimming" | "pool" | "openwater" => "Swim",
        "walk" | "walking" => "Walk",
        "hike" | "hiking" | "trek" => "Hike",
        "row" | "rowing" | "erg" => "Rowing",
        "kayak" | "kayaking" => "Kayaking",
        "canoe" => "Canoeing",
        "paddle" | "sup" | "paddleboard" => "StandUpPaddling",
        "ski" | "alpine" | "downhillski" => "AlpineSki",
        "backcountry" | "skitour" | "skimo" => "BackcountrySki",
        "nordic" | "xcski" | "crosscountryski" => "NordicSki",
        "snowboard" | "snowboarding" => "Snowboard",
        "strength" | "weights" | "lifting" | "gym" => "WeightTraining",
        "crossfit" => "Crossfit",
        "hiit" | "intervaltraining" => "HighIntensityIntervalTraining",
        "yoga" => "Yoga",
        "pilates" => "Pilates",
        "soccer" | "football" => "Soccer",
        "tennis" => "Tennis",
        "golf" => "Golf",
        _ => return RUN,
    };
    parse(key)
}

/// Best-effort distances for a sport, in metres, in display order.
///
/// These are the marks athletes actually compare: track and road distances for
/// running, standard time-trial distances for riding, pool events for swimming.
pub fn best_effort_distances(sp: &Sport) -> &'static [(f64, &'static str)] {
    const RUN: &[(f64, &str)] = &[
        (400.0, "400 m"),
        (1000.0, "1 km"),
        (1609.344, "1 mile"),
        (5000.0, "5 km"),
        (10000.0, "10 km"),
        (15000.0, "15 km"),
        (16093.44, "10 miles"),
        (21097.5, "Half marathon"),
        (30000.0, "30 km"),
        (42195.0, "Marathon"),
    ];
    const CYCLE: &[(f64, &str)] = &[
        (1000.0, "1 km"),
        (5000.0, "5 km"),
        (10000.0, "10 km"),
        (20000.0, "20 km"),
        (40000.0, "40 km"),
        (80467.2, "50 miles"),
        (100000.0, "100 km"),
        (160934.4, "100 miles"),
    ];
    const SWIM: &[(f64, &str)] = &[
        (100.0, "100 m"),
        (200.0, "200 m"),
        (400.0, "400 m"),
        (800.0, "800 m"),
        (1500.0, "1500 m"),
        (1900.0, "1900 m"),
        (3850.0, "2.4 miles"),
    ];
    const GENERIC: &[(f64, &str)] = &[(1000.0, "1 km"), (5000.0, "5 km"), (10000.0, "10 km")];
    match sp.family {
        Run => RUN,
        Cycle => CYCLE,
        Swim => SWIM,
        _ => GENERIC,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_sport_is_unique_and_sane() {
        for (i, a) in SPORTS.iter().enumerate() {
            assert!(a.met >= 1.0 && a.met < 20.0, "{} met {}", a.key, a.met);
            for b in &SPORTS[i + 1..] {
                assert_ne!(a.key, b.key);
            }
        }
    }

    #[test]
    fn aliases_resolve() {
        assert_eq!(parse("trail run").key, "TrailRun");
        assert_eq!(parse("MTB").key, "MountainBikeRide");
        assert_eq!(parse("cycling").key, "Ride");
        assert_eq!(parse("pool").key, "Swim");
        assert_eq!(parse("gym").key, "WeightTraining");
        assert_eq!(parse("nonsense").key, "Run");
    }

    #[test]
    fn display_metrics_match_the_sport() {
        assert_eq!(parse("Ride").metric, Speed);
        assert_eq!(parse("Swim").metric, SwimPace);
        assert_eq!(parse("Run").metric, Pace);
        assert_eq!(parse("Yoga").metric, NoMetric);
        assert!(!parse("Yoga").gap);
        assert!(parse("TrailRun").gap);
    }

    #[test]
    fn best_effort_tables_are_ordered() {
        for sp in SPORTS {
            let d = best_effort_distances(sp);
            assert!(!d.is_empty());
            let mut prev = 0.0;
            for (m, _) in d {
                assert!(*m > prev, "{} not ascending", sp.key);
                prev = *m;
            }
        }
    }
}

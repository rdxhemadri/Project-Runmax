//! Unit handling.
//!
//! Internally every speed is metres per second and every distance is metres.
//! Pace is stored as **seconds per kilometre** because that is the unit runners
//! and coaches actually speak in; it is a reciprocal of speed, so conversion is
//! deliberately explicit to avoid the classic "divide instead of invert" bug.

pub const MILE_M: f64 = 1609.344;

/// Metres per second -> seconds per kilometre.
///
/// Returns `f64::INFINITY` for a stopped athlete instead of producing a
/// nonsensical pace, which keeps downstream comparisons well defined.
#[inline]
pub fn mps_to_sec_per_km(mps: f64) -> f64 {
    if mps <= 0.0001 {
        f64::INFINITY
    } else {
        1000.0 / mps
    }
}

/// Seconds per kilometre -> metres per second.
#[inline]
pub fn sec_per_km_to_mps(sec_per_km: f64) -> f64 {
    if !sec_per_km.is_finite() || sec_per_km <= 0.0 {
        0.0
    } else {
        1000.0 / sec_per_km
    }
}

/// Seconds per kilometre -> seconds per mile (for imperial display).
#[inline]
pub fn sec_per_km_to_sec_per_mile(sec_per_km: f64) -> f64 {
    sec_per_km * (MILE_M / 1000.0)
}

/// Km/h, only ever used for display.
#[inline]
pub fn mps_to_kmh(mps: f64) -> f64 {
    mps * 3.6
}

/// Format a duration as `h:mm:ss` or `m:ss`.
pub fn fmt_clock(total_seconds: f64) -> String {
    if !total_seconds.is_finite() || total_seconds < 0.0 {
        return "--:--".to_string();
    }
    let total = total_seconds.round() as u64;
    let h = total / 3600;
    let m = (total % 3600) / 60;
    let s = total % 60;
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

/// Format a pace (`s/km`) as `m:ss`, or `--:--` when not moving.
pub fn fmt_pace(sec_per_km: f64) -> String {
    if !sec_per_km.is_finite() || sec_per_km <= 0.0 || sec_per_km > 3600.0 {
        return "--:--".to_string();
    }
    let total = sec_per_km.round() as u64;
    format!("{}:{:02}", total / 60, total % 60)
}

/// Signed delta in seconds, spoken as a magnitude by the coach.
pub fn fmt_delta(seconds: f64) -> String {
    let v = seconds.abs();
    if v < 10.0 {
        format!("{v:.0}")
    } else {
        format!("{v:.0}")
    }
}

/// One metre in yards.
pub const YARD_M: f64 = 0.9144;

/// Format a speed for the sport's own metric.
///
/// A ride is spoken in km/h, a swim in min per 100 m, a run in min per km. The
/// same number means different things in each, so the sport decides, not the
/// caller.
pub fn fmt_metric(mps: f64, metric: crate::sport::Metric, imperial: bool) -> String {
    use crate::sport::Metric;
    if !mps.is_finite() || mps <= 0.0001 {
        return "--".to_string();
    }
    match metric {
        Metric::Speed => {
            let v = if imperial { mps * 2.236_936_292_1 } else { mps * 3.6 };
            if imperial {
                format!("{v:.1} mph")
            } else {
                format!("{v:.1} km/h")
            }
        }
        Metric::SwimPace => {
            // Time per 100 m (or per 100 yd in imperial pools).
            let per = if imperial {
                100.0 * YARD_M / mps
            } else {
                100.0 / mps
            };
            format!(
                "{} /100{}",
                fmt_pace(per),
                if imperial { "yd" } else { "m" }
            )
        }
        Metric::Pace => {
            let p = mps_to_sec_per_km(mps);
            let p = if imperial {
                sec_per_km_to_sec_per_mile(p)
            } else {
                p
            };
            format!("{} /{}", fmt_pace(p), if imperial { "mi" } else { "km" })
        }
        Metric::None => String::new(),
    }
}

/// Same as [`fmt_metric`] but from a pace in seconds per kilometre, which is
/// what the HUD, splits and summaries already hold.
pub fn fmt_metric_pace(
    pace_s_per_km: f64,
    metric: crate::sport::Metric,
    imperial: bool,
) -> String {
    if !pace_s_per_km.is_finite() || pace_s_per_km <= 0.0 || pace_s_per_km > 36000.0 {
        return "--".to_string();
    }
    fmt_metric(sec_per_km_to_mps(pace_s_per_km), metric, imperial)
}

/// Elevation, in metres or feet.
pub fn fmt_elevation(metres: f64, imperial: bool) -> String {
    if !metres.is_finite() {
        return "--".to_string();
    }
    if imperial {
        format!("{:.0} ft", metres / 0.3048)
    } else {
        format!("{metres:.0} m")
    }
}

/// Distance in metres formatted for the HUD (km with two decimals, or m).
pub fn fmt_distance(metres: f64, imperial: bool) -> String {
    if imperial {
        let miles = metres / MILE_M;
        if miles < 0.1 {
            format!("{:.0} yd", metres / 0.9144)
        } else {
            format!("{miles:.2} mi")
        }
    } else if metres < 1000.0 {
        format!("{metres:.0} m")
    } else {
        format!("{:.2} km", metres / 1000.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pace_round_trips() {
        let mps = sec_per_km_to_mps(300.0);
        assert!((mps - 3.3333).abs() < 1e-3);
        assert!((mps_to_sec_per_km(mps) - 300.0).abs() < 1e-6);
    }

    #[test]
    fn stopped_athlete_has_infinite_pace() {
        assert!(mps_to_sec_per_km(0.0).is_infinite());
        assert_eq!(sec_per_km_to_mps(f64::INFINITY), 0.0);
    }

    #[test]
    fn formatting() {
        assert_eq!(fmt_clock(3725.0), "1:02:05");
        assert_eq!(fmt_clock(65.0), "1:05");
        assert_eq!(fmt_pace(305.4), "5:05");
        assert_eq!(fmt_pace(f64::INFINITY), "--:--");
        assert_eq!(fmt_distance(1240.0, false), "1.24 km");
        assert_eq!(fmt_distance(420.0, false), "420 m");
    }

    #[test]
    fn sport_metrics_format_correctly() {
        use crate::sport::Metric;
        assert_eq!(fmt_metric(10.0, Metric::Speed, false), "36.0 km/h");
        assert_eq!(fmt_metric(2.0, Metric::SwimPace, false), "0:50 /100m");
        assert_eq!(fmt_metric(3.3333, Metric::Pace, false), "5:00 /km");
        assert_eq!(fmt_metric(3.3333, Metric::Pace, true), "8:03 /mi");
        assert_eq!(fmt_metric(0.0, Metric::Speed, false), "--");
        assert_eq!(fmt_metric_pace(300.0, Metric::Pace, false), "5:00 /km");
    }

    #[test]
    fn imperial_conversions() {
        assert_eq!(fmt_elevation(100.0, true), "328 ft");
        assert_eq!(fmt_elevation(100.0, false), "100 m");
        assert_eq!(fmt_distance(1609.344, true), "1.00 mi");
    }
}

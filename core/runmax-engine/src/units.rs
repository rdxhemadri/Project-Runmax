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
}

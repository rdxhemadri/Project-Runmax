//! Intensity zones.
//!
//! There is no single "correct" zone system. The engine therefore stores zones
//! as plain boundary arrays with a named preset, and lets the athlete pick:
//!
//! * [`ZonePreset::Norwegian5`] - the 5-zone scale used by the Norwegian
//!   federation and described by Seiler (2010) and the Norwegian session-model
//!   literature: 60-72 / 72-82 / 82-87 / 87-93 / 93-100 % of HRmax.
//! * [`ZonePreset::SevenHr`] - Strava-style 7 zone %HRmax scale.
//! * [`ZonePreset::Lthr5`] - 5 zones anchored on lactate-threshold HR, which is
//!   far more stable day to day than %HRmax.
//! * [`ZonePreset::Pace6`] - 6 pace zones anchored on threshold pace (LT2 /
//!   critical speed), which is what the live coach actually controls.
//! * [`ZonePreset::Custom`] - anything the athlete typed in.
//!
//! All boundaries are stored as **upper bounds**, so zone `i` spans
//! `upper[i-1] .. upper[i]` with `upper[-1] = 0` for pace (or `floor` for HR).

use crate::units;

pub const MAX_ZONES: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ZoneKind {
    HeartRate,
    Pace,
    Power,
    Rpe,
}

#[derive(Clone, Copy, Debug)]
pub struct Zone {
    pub index: u8,
    pub name: &'static str,
    /// Lower bound, inclusive.
    pub low: f64,
    /// Upper bound, exclusive (last zone uses +inf for pace / 300 bpm for HR).
    pub high: f64,
}

/// A zone set: `n` zones described by `n` upper bounds.
#[derive(Clone, Copy, Debug)]
pub struct Zones {
    kind: ZoneKind,
    preset: ZonePreset,
    upper: [f64; MAX_ZONES],
    n: usize,
    names: [&'static str; MAX_ZONES],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ZonePreset {
    Norwegian5,
    SevenHr,
    Lthr5,
    Pace6,
    Power5,
    Custom,
}

const NAMES_HR5: [&str; 5] = ["Recovery", "Endurance", "Steady", "Threshold", "VO2max"];
const NAMES_HR7: [&str; 7] = [
    "Recovery",
    "Easy",
    "Moderate",
    "Steady",
    "Threshold",
    "VO2max",
    "Sprint",
];
const NAMES_POWER5: [&str; 5] = ["Active recovery", "Endurance", "Tempo", "Threshold", "VO2max"];
const NAMES_PACE6: [&str; 6] = [
    "Recovery",
    "Endurance",
    "Tempo",
    "Threshold",
    "VO2max",
    "Speed",
];

impl Zones {
    fn empty(kind: ZoneKind, preset: ZonePreset) -> Self {
        Self {
            kind,
            preset,
            upper: [0.0; MAX_ZONES],
            n: 0,
            names: ["Zone"; MAX_ZONES],
        }
    }

    fn push(&mut self, name: &'static str, upper: f64) {
        if self.n < MAX_ZONES {
            self.names[self.n] = name;
            self.upper[self.n] = upper;
            self.n += 1;
        }
    }

    /// 5-zone HR scale from max HR (Norwegian practice).
    pub fn norwegian_hr(max_hr: f64) -> Self {
        let mut z = Self::empty(ZoneKind::HeartRate, ZonePreset::Norwegian5);
        for (i, pct) in [0.60, 0.72, 0.82, 0.87, 0.935].iter().enumerate() {
            z.push(NAMES_HR5[i], max_hr * pct);
        }
        z
    }

    /// 7-zone HR scale from max HR (Strava-like granularity).
    pub fn seven_hr(max_hr: f64) -> Self {
        let mut z = Self::empty(ZoneKind::HeartRate, ZonePreset::SevenHr);
        for (i, pct) in [0.60, 0.70, 0.80, 0.87, 0.92, 0.97, 1.05].iter().enumerate() {
            z.push(NAMES_HR7[i], max_hr * pct);
        }
        z
    }

    /// 5-zone HR scale from lactate-threshold HR (Friel-style, running).
    pub fn lthr5(lthr: f64) -> Self {
        let mut z = Self::empty(ZoneKind::HeartRate, ZonePreset::Lthr5);
        for (i, pct) in [0.81, 0.89, 0.94, 1.00, 1.06].iter().enumerate() {
            z.push(NAMES_HR5[i], lthr * pct);
        }
        z
    }

    /// 6 pace zones from threshold pace (seconds per km at LT2 / critical
    /// speed).
    ///
    /// Pace is a reciprocal, so bounds are stored internally as **speeds** in
    /// m/s (ascending) and converted to pace whenever they are exposed. Storing
    /// paces ascending would invert the zone order and silently map a threshold
    /// pace to zone 1.
    pub fn pace6(threshold_pace_s_per_km: f64) -> Self {
        let v = units::sec_per_km_to_mps(threshold_pace_s_per_km);
        let mut z = Self::empty(ZoneKind::Pace, ZonePreset::Pace6);
        // Upper speed bounds of zones 1..5, as a fraction of threshold speed.
        // Z2 tops out at 0.82 vLT2 (just under VT1 for most runners), Z4 is
        // threshold, Z5 is 5k effort and up.
        for (i, f) in [0.68, 0.82, 0.90, 1.00, 1.08].iter().enumerate() {
            z.push(NAMES_PACE6[i], v * f);
        }
        z.push(NAMES_PACE6[5], 12.0); // 12 m/s ceiling: sprint territory
        z
    }

    /// 5 power zones from FTP (Coggan's classic bands: 55/75/90/105/120 %).
    ///
    /// Power zones are the one scale where "zone 4" has a fixed, agreed
    /// meaning, because they are anchored on a measured threshold rather than
    /// on a percentage of an unmeasured maximum.
    pub fn power5(ftp_watts: f64) -> Self {
        let mut z = Self::empty(ZoneKind::Power, ZonePreset::Power5);
        let ftp = if ftp_watts.is_finite() && ftp_watts > 0.0 {
            ftp_watts
        } else {
            250.0
        };
        for (i, pct) in [0.55, 0.75, 0.90, 1.05, 1.20].iter().enumerate() {
            z.push(NAMES_POWER5[i], ftp * pct);
        }
        z
    }

    /// Build a custom HR zone set from absolute bpm upper bounds.
    pub fn custom_hr(bounds: &[f64]) -> Option<Self> {
        if bounds.len() < 2 || bounds.len() > MAX_ZONES {
            return None;
        }
        let mut z = Self::empty(ZoneKind::HeartRate, ZonePreset::Custom);
        for (i, b) in bounds.iter().enumerate() {
            z.push(NAMES_HR7[i.min(NAMES_HR7.len() - 1)], *b);
        }
        Some(z)
    }

    /// Build a custom pace zone set from seconds-per-km upper bounds,
    /// increasing (slowest first); converted to speeds internally.
    pub fn custom_pace(bounds: &[f64]) -> Option<Self> {
        if bounds.len() < 2 || bounds.len() > MAX_ZONES {
            return None;
        }
        let mut z = Self::empty(ZoneKind::Pace, ZonePreset::Custom);
        for (i, b) in bounds.iter().enumerate() {
            let speed = units::sec_per_km_to_mps(*b);
            z.push(NAMES_PACE6[i.min(NAMES_PACE6.len() - 1)], speed);
        }
        Some(z)
    }

    pub fn count(&self) -> usize {
        self.n
    }

    pub fn kind(&self) -> ZoneKind {
        self.kind
    }

    pub fn preset(&self) -> ZonePreset {
        self.preset
    }

    /// Zones numbered 1..=n, expressed in the zone kind's own unit (bpm, or
    /// seconds per km for pace, where `low` is the faster bound).
    pub fn zones(&self) -> impl Iterator<Item = Zone> + '_ {
        (0..self.n).map(move |i| {
            let (low, high) = self.raw_bounds(i);
            let (low, high) = self.to_display(low, high);
            Zone {
                index: (i + 1) as u8,
                name: self.names[i],
                low,
                high,
            }
        })
    }

    fn raw_bounds(&self, i: usize) -> (f64, f64) {
        let low = if i == 0 { 0.0 } else { self.upper[i - 1] };
        (low, self.upper[i])
    }

    fn to_display(&self, low: f64, high: f64) -> (f64, f64) {
        match self.kind {
            ZoneKind::Pace => (
                units::mps_to_sec_per_km(high),
                units::mps_to_sec_per_km(low),
            ),
            _ => (low, high),
        }
    }

    /// Zone containing `value`, 1-based. Returns 0 when below the first zone
    /// (resting heart rate), which keeps "not training" distinct from "zone 1".
    pub fn zone_of(&self, value: f64) -> u8 {
        if !value.is_finite() || value <= 0.0 {
            return 0;
        }
        let v = match self.kind {
            ZoneKind::Pace => units::sec_per_km_to_mps(value),
            _ => value,
        };
        for i in 0..self.n {
            // Upper bounds are inclusive: threshold pace is the top of the
            // threshold zone, not the bottom of the next one. This also stops
            // float equality from pushing an exact threshold into Z5.
            if v <= self.upper[i] {
                let low = if i == 0 { 0.0 } else { self.upper[i - 1] };
                if v < low {
                    return 0;
                }
                return (i + 1) as u8;
            }
        }
        self.n as u8
    }

    /// Bounds of a 1-based zone in display units. For pace the tuple is
    /// `(faster_pace, slower_pace)`, i.e. ascending, so callers can treat it the
    /// same way as a bpm band.
    pub fn bounds(&self, zone: u8) -> Option<(f64, f64)> {
        if zone == 0 || zone as usize > self.n {
            return None;
        }
        let (low, high) = self.raw_bounds(zone as usize - 1);
        Some(self.to_display(low, high))
    }

    pub fn name(&self, zone: u8) -> &'static str {
        if zone == 0 {
            "Rest"
        } else {
            self.names[(zone as usize - 1).min(self.n.saturating_sub(1))]
        }
    }

    /// Human label such as `"Z3 Steady"`.
    pub fn label(&self, zone: u8) -> String {
        if zone == 0 {
            "Rest".to_string()
        } else {
            format!("Z{} {}", zone, self.name(zone))
        }
    }
}

/// Prescribed-vs-actual time in zone, seconds.
#[derive(Clone, Copy, Debug, Default)]
pub struct ZoneTime {
    pub seconds: [f64; MAX_ZONES + 1],
}

impl ZoneTime {
    pub fn add(&mut self, zone: u8, dt_s: f64) {
        let i = (zone as usize).min(MAX_ZONES);
        self.seconds[i] += dt_s.max(0.0);
    }

    pub fn get(&self, zone: u8) -> f64 {
        self.seconds[(zone as usize).min(MAX_ZONES)]
    }

    pub fn total(&self) -> f64 {
        self.seconds.iter().sum()
    }

    /// Share of time in a zone, 0..1.
    pub fn fraction(&self, zone: u8) -> f64 {
        let t = self.total();
        if t <= 0.0 {
            0.0
        } else {
            self.get(zone) / t
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn norwegian_zone_boundaries() {
        let z = Zones::norwegian_hr(200.0);
        assert_eq!(z.count(), 5);
        assert_eq!(z.bounds(1), Some((0.0, 120.0)));
        assert_eq!(z.bounds(2), Some((120.0, 144.0)));
        assert_eq!(z.zone_of(130.0), 2);
        assert_eq!(z.zone_of(100.0), 1);
        assert_eq!(z.zone_of(190.0), 5);
        assert_eq!(z.label(4), "Z4 Threshold");
    }

    #[test]
    fn pace_zones_are_ordered_fast_to_slow() {
        let z = Zones::pace6(300.0); // 5:00/km threshold
        // Zone 1 (recovery) is anything slower than ~7:21/km.
        let (z1_fast, _z1_slow) = z.bounds(1).unwrap();
        assert!((z1_fast - 441.0).abs() < 2.0, "z1 {z1_fast}");
        // Threshold pace sits exactly at the top of zone 4.
        assert_eq!(z.zone_of(300.0), 4);
        assert_eq!(z.zone_of(299.0), 5);
        assert_eq!(z.zone_of(500.0), 1);
        assert_eq!(z.zone_of(240.0), 6);
        assert_eq!(z.zone_of(3000.0), 1); // standing still is still zone 1 for pace
    }

    #[test]
    fn lthr_anchors() {
        let z = Zones::lthr5(170.0);
        assert_eq!(z.zone_of(170.0 - 0.1), 4);
        assert!((z.bounds(4).unwrap().1 - 170.0).abs() < 1e-9);
    }

    #[test]
    fn power_zones_anchor_on_ftp() {
        let z = Zones::power5(250.0);
        assert_eq!(z.count(), 5);
        assert_eq!(z.zone_of(200.0), 3);
        assert_eq!(z.zone_of(250.0), 4);
        assert_eq!(z.zone_of(400.0), 5);
        assert_eq!(z.bounds(1), Some((0.0, 137.5)));
    }

    #[test]
    fn custom_rejects_bad_input() {
        assert!(Zones::custom_hr(&[150.0]).is_none());
        assert!(Zones::custom_hr(&[120.0, 140.0, 160.0]).is_some());
    }

    #[test]
    fn zone_time_fractions() {
        let mut zt = ZoneTime::default();
        zt.add(2, 30.0);
        zt.add(2, 30.0);
        zt.add(4, 40.0);
        assert!((zt.fraction(2) - 0.6).abs() < 1e-9);
        assert!((zt.total() - 100.0).abs() < 1e-9);
    }
}

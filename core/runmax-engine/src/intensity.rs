//! Intensity presets: what "zone 2" actually means, in numbers the coach can
//! enforce.
//!
//! The user-facing idea is simple: pick an intensity (Z1..Z6, or type your own
//! band) and the app holds you there. Underneath, a preset is three bands that
//! describe the same physiological state:
//!
//! * a **pace** band, as a multiple of threshold pace (LT2 / critical speed),
//! * a **heart-rate** band, as a fraction of HRmax,
//! * an **RPE** band on Borg CR10.
//!
//! Pace is the control variable (it responds in seconds); HR and RPE are
//! observation variables (HR lags 30-90 s, RPE needs a human). So the coach
//! targets pace and uses the other two to sanity-check, which is the same
//! division of labour a coach with a stopwatch and a heart-rate strap uses.
//!
//! Where the numbers come from:
//!
//! * The 6-band layout and the Z1 62-82 %HRmax / Z2 82-92 % / Z3 92-97 % /
//!   Z4 >97 % split follow the five-zone scale used in Norwegian distance
//!   running (Tjelta 2016, reproduced in the systematic review of the
//!   double-threshold method, *Scientific Journal of Sport and Performance*
//!   2024) and the session-model review in *Sports Medicine* 2024. Runmax splits
//!   the easy band into Z1/Z2 and the threshold band into Z3/Z4, which gives six
//!   bands without inventing a seventh.
//! * The pace multiples are the ratios between Daniels' training paces at a
//!   given VDOT: E ≈ 1.16-1.30 × T, M ≈ 1.07-1.17 × T, T = 1.00, I ≈ 0.90-1.00
//!   × T, R ≈ 0.80-0.90 × T. See `vdot.rs`, where the same equations are
//!   solved directly.
//! * **Sub-threshold discipline.** Elite practice is not "hit threshold", it is
//!   "sit just under it": Bakken's guidance is to run the *lower* end of the
//!   threshold range because going over costs recovery without adding the
//!   adaptation (Runner's World 2026 interview; *Sports Medicine* 2024). Hence
//!   [`IntensityPreset::prefer_slow_end`], which biases the coach's target to
//!   the slow side of Z4 instead of the middle.
//!
//! Custom bands are first-class: [`ZoneGoal::custom`] takes whatever the
//! athlete typed in, so the presets are a starting point rather than a cage.

/// One row of the intensity table.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct IntensityPreset {
    /// 1-based zone number.
    pub zone: u8,
    pub name: &'static str,
    pub purpose: &'static str,
    /// Pace as a multiple of threshold pace: `(fast, slow)`. Multiplying a pace
    /// by a number > 1 makes it slower, so `fast.0 < slow.1` always.
    pub pace_factor: (f64, f64),
    /// Heart rate as a fraction of HRmax: `(low, high)`.
    pub hr_factor: (f64, f64),
    /// Borg CR10.
    pub rpe: (u8, u8),
    /// Bias the target to the slower end of the pace band (sub-threshold work).
    pub prefer_slow_end: bool,
}

/// The six presets, easiest first.
///
/// Deliberately a fixed array rather than a lookup table of structs: it is
/// `Copy`, costs 6 × 80 bytes of rodata, and the coach can index it without an
/// allocation on the per-fix path.
pub const PRESETS: [IntensityPreset; 6] = [
    IntensityPreset {
        zone: 1,
        name: "Recovery",
        purpose: "Flush the legs; conversational, nose-breathing easy.",
        pace_factor: (1.28, 1.45),
        hr_factor: (0.62, 0.72),
        rpe: (1, 3),
        prefer_slow_end: false,
    },
    IntensityPreset {
        zone: 2,
        name: "Endurance",
        purpose: "Aerobic base. The bulk of weekly volume belongs here.",
        pace_factor: (1.16, 1.30),
        hr_factor: (0.72, 0.82),
        rpe: (3, 5),
        prefer_slow_end: true,
    },
    IntensityPreset {
        zone: 3,
        name: "Steady",
        purpose: "Marathon-ish effort; controlled, sustainable for an hour.",
        pace_factor: (1.07, 1.17),
        hr_factor: (0.82, 0.87),
        rpe: (5, 6),
        prefer_slow_end: false,
    },
    IntensityPreset {
        zone: 4,
        name: "Threshold",
        purpose: "Comfortably hard, just under LT2. Aim at the slow end.",
        pace_factor: (0.98, 1.08),
        hr_factor: (0.87, 0.92),
        rpe: (6, 8),
        prefer_slow_end: true,
    },
    IntensityPreset {
        zone: 5,
        name: "VO2max",
        purpose: "3-5 min reps; the ceiling of aerobic power.",
        pace_factor: (0.90, 1.00),
        hr_factor: (0.92, 0.97),
        rpe: (8, 9),
        prefer_slow_end: false,
    },
    IntensityPreset {
        zone: 6,
        name: "Anaerobic",
        purpose: "Short and fast: strides, hills, 800 m pace and quicker.",
        pace_factor: (0.80, 0.92),
        hr_factor: (0.97, 1.05),
        rpe: (9, 10),
        prefer_slow_end: false,
    },
];

/// Preset by 1-based zone number.
pub fn preset(zone: u8) -> Option<IntensityPreset> {
    PRESETS.get((zone as usize).checked_sub(1)?).copied()
}

/// Preset by name, case-insensitive: "z2", "2", "endurance", "easy", "tempo",
/// "threshold", "vo2", "anaerobic". Aliases exist because athletes and coaches
/// use different words for the same band.
pub fn preset_by_name(name: &str) -> Option<IntensityPreset> {
    let n = name.trim().to_ascii_lowercase();
    let n = n.strip_prefix('z').unwrap_or(&n);
    if let Ok(z) = n.parse::<u8>() {
        return preset(z);
    }
    let zone = match n {
        "recovery" | "easy" | "jog" => 1,
        "endurance" | "aerobic" | "base" | "long" => 2,
        "steady" | "marathon" | "m" | "tempo" => 3,
        "threshold" | "t" | "lt" | "lthr" | "comfortablyhard" => 4,
        "vo2" | "vo2max" | "interval" | "i" => 5,
        "anaerobic" | "speed" | "rep" | "r" | "sprint" => 6,
        _ => return None,
    };
    preset(zone)
}

/// Resolve a Borg CR10 rating to the preset it describes.
///
/// There is no RPE sensor, so this is the only honest way to coach an RPE goal:
/// translate the athlete's words into the pace band that effort costs for them,
/// then coach pace. The mapping is the usual one (1-2 very easy, 3-4 easy,
/// 5-6 steady, 7 threshold, 8 VO2max, 9-10 anaerobic).
pub fn preset_for_rpe(rpe: u8) -> Option<IntensityPreset> {
    let zone = match rpe {
        0..=2 => 1,
        3..=4 => 2,
        5..=6 => 3,
        7 => 4,
        8 => 5,
        _ => 6,
    };
    preset(zone)
}

/// A concrete zone the athlete is holding, with resolved numbers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ZoneGoal {
    /// 1-based zone number; 0 for a custom band with no zone identity.
    pub zone: u8,
    pub name: &'static str,
    /// Pace band in seconds per km: `(fast, slow)`. NaN when pace is not
    /// controlled (e.g. a heart-rate-only session).
    pub pace: (f64, f64),
    /// Heart-rate band in bpm: `(low, high)`. NaN when HR is unavailable.
    pub hr: (f64, f64),
    /// Bias the target to the slower end of the pace band.
    pub prefer_slow_end: bool,
}

impl ZoneGoal {
    /// Resolve a preset against the athlete's anchors.
    ///
    /// `threshold_pace_s` is LT2 / critical-speed pace in seconds per km;
    /// `max_hr` is bpm. Either may be NaN, in which case that band is disabled
    /// and the coach works on the other one.
    pub fn from_preset(p: IntensityPreset, threshold_pace_s: f64, max_hr: f64) -> Self {
        let pace = if threshold_pace_s.is_finite() && threshold_pace_s > 0.0 {
            (
                threshold_pace_s * p.pace_factor.0,
                threshold_pace_s * p.pace_factor.1,
            )
        } else {
            (f64::NAN, f64::NAN)
        };
        let hr = if max_hr.is_finite() && max_hr > 0.0 {
            (max_hr * p.hr_factor.0, max_hr * p.hr_factor.1)
        } else {
            (f64::NAN, f64::NAN)
        };
        Self {
            zone: p.zone,
            name: p.name,
            pace,
            hr,
            prefer_slow_end: p.prefer_slow_end,
        }
    }

    /// Resolve a zone number against the athlete's anchors.
    pub fn zone(zone: u8, threshold_pace_s: f64, max_hr: f64) -> Option<Self> {
        preset(zone).map(|p| Self::from_preset(p, threshold_pace_s, max_hr))
    }

    /// Whatever the athlete typed in. Bounds in seconds per km `(fast, slow)`;
    /// pass NaN for a band you do not want enforced.
    pub fn custom(name: &'static str, pace: (f64, f64), hr: (f64, f64)) -> Self {
        Self {
            zone: 0,
            name,
            pace,
            hr,
            prefer_slow_end: false,
        }
    }

    /// Centre of the pace band the coach should aim at.
    ///
    /// Sub-threshold presets aim 65 % of the way to the slow edge, because
    /// overshooting a threshold session is a bigger error than undershooting it.
    pub fn target_pace(&self) -> f64 {
        let (fast, slow) = self.pace;
        if !fast.is_finite() || !slow.is_finite() {
            return f64::NAN;
        }
        if self.prefer_slow_end {
            fast + 0.65 * (slow - fast)
        } else {
            0.5 * (fast + slow)
        }
    }

    pub fn tolerance_s(&self) -> f64 {
        let (fast, slow) = self.pace;
        if fast.is_finite() && slow.is_finite() {
            ((slow - fast) * 0.5).clamp(3.0, 15.0)
        } else {
            8.0
        }
    }

    pub fn has_pace(&self) -> bool {
        self.pace.0.is_finite() && self.pace.1.is_finite() && self.pace.1 > self.pace.0
    }

    pub fn has_hr(&self) -> bool {
        self.hr.0.is_finite() && self.hr.1.is_finite() && self.hr.1 > self.hr.0
    }

    /// Short label for the HUD: "Z2 Endurance", "Z4 Threshold", or a custom name.
    pub fn label(&self) -> String {
        if self.zone == 0 {
            self.name.to_string()
        } else {
            format!("Z{} {}", self.zone, self.name)
        }
    }

    /// Where a measured value sits relative to the pace band: negative inside
    /// (fast side), positive outside (slow side). NaN when there is no band.
    pub fn pace_error(&self, pace_s: f64) -> f64 {
        if !self.has_pace() || !pace_s.is_finite() {
            return f64::NAN;
        }
        if pace_s < self.pace.0 {
            pace_s - self.pace.0
        } else if pace_s > self.pace.1 {
            pace_s - self.pace.1
        } else {
            0.0
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_are_ordered_and_sane() {
        let mut prev_slow = 0.0;
        for p in PRESETS {
            assert!(p.pace_factor.0 < p.pace_factor.1, "zone {}", p.zone);
            assert!(p.hr_factor.0 < p.hr_factor.1, "zone {}", p.zone);
            assert!(p.rpe.0 <= p.rpe.1);
            // Zones must get faster as the number rises.
            assert!(p.pace_factor.0 < prev_slow || prev_slow == 0.0);
            prev_slow = p.pace_factor.1;
        }
    }

    #[test]
    fn threshold_band_straddles_threshold_pace() {
        let g = ZoneGoal::zone(4, 300.0, 190.0).unwrap();
        assert!(g.pace.0 < 300.0 && g.pace.1 > 300.0);
        // Sub-threshold discipline: aim slower than LT2.
        assert!(g.target_pace() > 300.0, "got {}", g.target_pace());
        assert_eq!(g.label(), "Z4 Threshold");
    }

    #[test]
    fn easy_zone_is_actually_easy() {
        let g = ZoneGoal::zone(2, 300.0, 190.0).unwrap();
        assert!(g.pace.0 > 330.0, "Z2 must be well slower than threshold");
        assert!(g.has_hr());
        assert_eq!(g.hr.1, 190.0 * 0.82);
    }

    #[test]
    fn zone_errors_sign() {
        let g = ZoneGoal::zone(2, 300.0, 190.0).unwrap();
        assert_eq!(g.pace_error(g.target_pace()), 0.0);
        assert!(g.pace_error(g.pace.0 - 20.0) < 0.0, "too fast is negative");
        assert!(g.pace_error(g.pace.1 + 20.0) > 0.0, "too slow is positive");
    }

    #[test]
    fn names_and_aliases_resolve() {
        assert_eq!(preset_by_name("Z2").unwrap().zone, 2);
        assert_eq!(preset_by_name("threshold").unwrap().zone, 4);
        assert_eq!(preset_by_name("TEMPO").unwrap().zone, 3);
        assert_eq!(preset_by_name("vo2max").unwrap().zone, 5);
        assert_eq!(preset_by_name("nonsense").map(|p| p.zone), None);
        assert_eq!(preset(0).map(|p| p.zone), None);
        assert_eq!(preset(7).map(|p| p.zone), None);
    }

    #[test]
    fn rpe_maps_to_zones() {
        assert_eq!(preset_for_rpe(2).unwrap().zone, 1);
        assert_eq!(preset_for_rpe(4).unwrap().zone, 2);
        assert_eq!(preset_for_rpe(7).unwrap().zone, 4);
        assert_eq!(preset_for_rpe(10).unwrap().zone, 6);
    }

    #[test]
    fn custom_goal_survives_missing_anchors() {
        let g = ZoneGoal::from_preset(PRESETS[1], f64::NAN, f64::NAN);
        assert!(!g.has_pace() && !g.has_hr());
        assert!(g.target_pace().is_nan());
        let c = ZoneGoal::custom("My band", (290.0, 310.0), (f64::NAN, f64::NAN));
        assert!(c.has_pace() && !c.has_hr());
        assert!((c.target_pace() - 300.0).abs() < 1e-9);
    }
}

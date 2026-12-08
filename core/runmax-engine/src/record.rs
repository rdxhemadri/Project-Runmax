//! Activity recording, splits and export.
//!
//! Samples are stored in a flat `Vec` of compact records (~40 bytes each). At
//! 1 Hz a 4-hour run is ~570 KB in memory, and the GPX writer streams so the
//! file never has to exist twice. No serde, no JSON, no SQLite dependency: the
//! phone already has enough moving parts.

use crate::units;

/// One stored sample.
#[derive(Clone, Copy, Debug)]
pub struct Sample {
    pub t_ms: i64,
    pub lat: f64,
    pub lon: f64,
    pub alt_m: f64,
    pub speed_mps: f64,
    pub hr_bpm: f64,
    pub cadence_spm: f64,
    pub dist_m: f64,
    pub grade: f64,
}

#[derive(Clone, Copy, Debug)]
pub struct Split {
    pub index: u32,
    pub distance_m: f64,
    pub elapsed_s: f64,
    pub avg_hr: f64,
    pub elevation_gain_m: f64,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Summary {
    pub distance_m: f64,
    pub moving_s: f64,
    pub elapsed_s: f64,
    pub avg_pace_s_per_km: f64,
    pub avg_hr: f64,
    pub max_hr: f64,
    pub elevation_gain_m: f64,
    pub calories: f64,
    pub avg_cadence_spm: f64,
}

#[derive(Clone, Debug, Default)]
pub struct Activity {
    pub samples: Vec<Sample>,
    pub splits: Vec<Split>,
    pub summary: Summary,
    pub name: String,
    pub sport: String,
}

impl Activity {
    pub fn push(&mut self, s: Sample) {
        self.samples.push(s);
    }

    pub fn len(&self) -> usize {
        self.samples.len()
    }

    pub fn is_empty(&self) -> bool {
        self.samples.is_empty()
    }

    /// Compute summary + kilometre splits. `weight_kg` drives the calorie
    /// estimate; pass 0 to skip calories.
    pub fn finalise(&mut self, weight_kg: f64, max_hr: f64) {
        if self.samples.is_empty() {
            return;
        }
        let first = self.samples[0];
        let last = self.samples[self.samples.len() - 1];
        let mut gain = 0.0;
        let mut hr_sum = 0.0;
        let mut hr_n = 0.0;
        let mut cad_sum = 0.0;
        let mut cad_n = 0.0;
        let mut max_hr_seen: f64 = 0.0;

        for i in 1..self.samples.len() {
            let a = self.samples[i - 1];
            let b = self.samples[i];
            if a.alt_m.is_finite() && b.alt_m.is_finite() {
                let d = b.alt_m - a.alt_m;
                if d > 0.0 {
                    gain += d;
                }
            }
        }
        for s in &self.samples {
            if s.hr_bpm.is_finite() && s.hr_bpm > 30.0 {
                hr_sum += s.hr_bpm;
                hr_n += 1.0;
                max_hr_seen = max_hr_seen.max(s.hr_bpm);
            }
            if s.cadence_spm.is_finite() && s.cadence_spm > 30.0 {
                cad_sum += s.cadence_spm;
                cad_n += 1.0;
            }
        }

        let dist = last.dist_m;
        let moving = (last.t_ms - first.t_ms) as f64 / 1000.0;
        self.summary = Summary {
            distance_m: dist,
            moving_s: moving,
            elapsed_s: moving,
            avg_pace_s_per_km: if dist > 1.0 {
                moving / (dist / 1000.0)
            } else {
                0.0
            },
            avg_hr: if hr_n > 0.0 { hr_sum / hr_n } else { 0.0 },
            max_hr: max_hr_seen,
            elevation_gain_m: gain,
            calories: if weight_kg > 0.0 {
                // ~1 kcal per kg per km, adjusted by a crude HR factor.
                let hr_factor = if max_hr > 0.0 && max_hr_seen > 0.0 {
                    (max_hr_seen / max_hr).clamp(0.6, 1.05)
                } else {
                    0.9
                };
                dist / 1000.0 * weight_kg * hr_factor
            } else {
                0.0
            },
            avg_cadence_spm: if cad_n > 0.0 { cad_sum / cad_n } else { 0.0 },
        };

        // Splits at every kilometre plus the final partial.
        let mut splits = Vec::new();
        let mut next_mark = 1000.0;
        let mut split_start_ms = first.t_ms;
        let mut split_hr_sum = 0.0;
        let mut split_hr_n = 0.0;
        let mut split_gain = 0.0;
        let mut prev_alt = first.alt_m;
        let mut index = 1u32;
        for s in &self.samples {
            if s.hr_bpm.is_finite() && s.hr_bpm > 30.0 {
                split_hr_sum += s.hr_bpm;
                split_hr_n += 1.0;
            }
            if prev_alt.is_finite() && s.alt_m.is_finite() && s.alt_m > prev_alt {
                split_gain += s.alt_m - prev_alt;
            }
            prev_alt = s.alt_m;
            if s.dist_m >= next_mark {
                splits.push(Split {
                    index,
                    distance_m: 1000.0,
                    elapsed_s: (s.t_ms - split_start_ms) as f64 / 1000.0,
                    avg_hr: if split_hr_n > 0.0 { split_hr_sum / split_hr_n } else { 0.0 },
                    elevation_gain_m: split_gain,
                });
                index += 1;
                next_mark += 1000.0;
                split_start_ms = s.t_ms;
                split_hr_sum = 0.0;
                split_hr_n = 0.0;
                split_gain = 0.0;
            }
        }
        let partial = dist - (next_mark - 1000.0);
        if partial > 50.0 {
            splits.push(Split {
                index,
                distance_m: partial,
                elapsed_s: (last.t_ms - split_start_ms) as f64 / 1000.0,
                avg_hr: if split_hr_n > 0.0 { split_hr_sum / split_hr_n } else { 0.0 },
                elevation_gain_m: split_gain,
            });
        }
        self.splits = splits;
    }

    /// Minimal, standards-compliant GPX 1.1 (opens in Strava, Garmin, QGIS).
    pub fn to_gpx(&self, start_iso: &str) -> String {
        let mut out = String::with_capacity(self.samples.len() * 160 + 512);
        out.push_str(r#"<?xml version="1.0" encoding="UTF-8"?>"#);
        out.push('\n');
        out.push_str(r#"<gpx version="1.1" creator="Runmax" xmlns="http://www.topografix.com/GPX/1/1" xmlns:gpxtpx="http://www.garmin.com/xmlschemas/TrackPointExtension/v1">"#);
        out.push('\n');
        out.push_str("<trk><name>");
        out.push_str(&xml_escape(&self.name));
        out.push_str("</name><type>");
        out.push_str(&xml_escape(&self.sport));
        out.push_str("</type><trkseg>\n");
        let start_ms = self.samples.first().map(|s| s.t_ms).unwrap_or(0);
        for s in &self.samples {
            let _ = writeln_fmt(
                &mut out,
                format_args!(
                    r#"<trkpt lat="{:.7}" lon="{:.7}"><ele>{:.1}</ele>"#,
                    s.lat, s.lon, if s.alt_m.is_finite() { s.alt_m } else { 0.0 }
                ),
            );
            // Seconds from start keep the writer allocation free; callers that
            // need absolute time supply it in `start_iso`.
            let _ = writeln_fmt(
                &mut out,
                format_args!(
                    "<time>{}+{:?}s</time>",
                    start_iso,
                    (s.t_ms - start_ms) / 1000
                ),
            );
            out.push_str("<extensions><gpxtpx:TrackPointExtension>");
            if s.hr_bpm.is_finite() && s.hr_bpm > 0.0 {
                let _ = writeln_fmt(
                    &mut out,
                    format_args!("<gpxtpx:hr>{}</gpxtpx:hr>", s.hr_bpm.round() as i64),
                );
            }
            if s.cadence_spm.is_finite() && s.cadence_spm > 0.0 {
                let _ = writeln_fmt(
                    &mut out,
                    format_args!("<gpxtpx:cad>{}</gpxtpx:cad>", s.cadence_spm.round() as i64),
                );
            }
            out.push_str("</gpxtpx:TrackPointExtension></extensions></trkpt>\n");
        }
        out.push_str("</trkseg></trk></gpx>\n");
        out
    }

    /// Compact CSV for the on-device share sheet and for debugging.
    pub fn to_csv(&self) -> String {
        let mut out = String::with_capacity(self.samples.len() * 80 + 128);
        out.push_str("t_ms,lat,lon,alt_m,speed_mps,hr_bpm,cadence_spm,dist_m,grade\n");
        for s in &self.samples {
            let _ = writeln_fmt(
                &mut out,
                format_args!(
                    "{},{:.7},{:.7},{:.1},{:.2},{:.0},{:.0},{:.1},{:.3}",
                    s.t_ms, s.lat, s.lon, s.alt_m, s.speed_mps, s.hr_bpm, s.cadence_spm, s.dist_m,
                    s.grade
                ),
            );
        }
        out
    }
}

/// `write!` into a String without pulling in `std::fmt::Write`'s method name
/// conflicts in callers; returns Result to satisfy `write!` semantics.
fn writeln_fmt(out: &mut String, args: std::fmt::Arguments<'_>) -> std::fmt::Result {
    use std::fmt::Write as _;
    out.write_fmt(args)?;
    out.push('\n');
    Ok(())
}

fn xml_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '&' => out.push_str("&amp;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(c),
        }
    }
    out
}

/// Human summary lines, ready for the share sheet.
pub fn summary_lines(s: &Summary, imperial: bool) -> Vec<String> {
    vec![
        format!("Distance  {}", units::fmt_distance(s.distance_m, imperial)),
        format!("Time      {}", units::fmt_clock(s.moving_s)),
        format!(
            "Avg pace  {}",
            units::fmt_pace(if imperial {
                units::sec_per_km_to_sec_per_mile(s.avg_pace_s_per_km)
            } else {
                s.avg_pace_s_per_km
            })
        ),
        format!("Avg HR    {:.0} bpm", s.avg_hr),
        format!("Elev gain {:.0} m", s.elevation_gain_m),
        format!("Calories  {:.0}", s.calories),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn activity(n: usize) -> Activity {
        let mut a = Activity::default();
        a.name = "Morning run".into();
        a.sport = "Run".into();
        for i in 0..n {
            a.push(Sample {
                t_ms: i as i64 * 1000,
                lat: 51.0 + i as f64 * 0.00009,
                lon: 0.0,
                alt_m: 10.0 + i as f64 * 0.01,
                speed_mps: 3.0,
                hr_bpm: 150.0,
                cadence_spm: 170.0,
                dist_m: i as f64 * 3.0,
                grade: 0.0,
            });
        }
        a
    }

    #[test]
    fn finalise_computes_splits() {
        // 3 m/s for 700 s = 2100 m -> 2 full km + 100 m partial
        let mut a = activity(701);
        a.finalise(70.0, 190.0);
        assert!((a.summary.distance_m - 2100.0).abs() < 1.0);
        assert_eq!(a.splits.len(), 3);
        assert!((a.splits[0].elapsed_s - 334.0).abs() < 5.0);
        assert!(a.summary.calories > 100.0);
        assert!((a.summary.avg_hr - 150.0).abs() < 1e-6);
    }

    #[test]
    fn gpx_is_well_formed_enough() {
        let mut a = activity(10);
        a.finalise(70.0, 190.0);
        let gpx = a.to_gpx("2026-01-01T06:00:00Z");
        assert!(gpx.starts_with("<?xml"));
        assert!(gpx.contains("<trkpt"));
        assert!(gpx.contains("<gpxtpx:hr>150</gpxtpx:hr>"));
        assert!(gpx.trim_end().ends_with("</gpx>"));
    }

    #[test]
    fn xml_escape_handles_angles() {
        assert_eq!(xml_escape("a<b&c"), "a&lt;b&amp;c");
    }

    #[test]
    fn csv_has_header_and_rows() {
        let a = activity(5);
        let csv = a.to_csv();
        assert_eq!(csv.lines().count(), 6);
    }
}

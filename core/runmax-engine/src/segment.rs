//! Local route segments: match a saved route against a finished run.
//!
//! A segment here is a route the athlete kept from an earlier run, so a later
//! run of the same route gets a time and a best. There is no server and no
//! leaderboard: the only competitor is the athlete's own history.
//!
//! The matcher is a port of the greedy algorithm in the open-source
//! workout-tracker (`pkg/database/route_segment_matching.go`): a track point may
//! start the segment when it is within `tolerance_m` of the segment's first
//! point, then the segment's points are consumed in order by later track points.
//! Direction is therefore implied (forward only), a parallel road is rejected,
//! and a pass counts only when the matched distance is at least 90 % of the
//! segment length.
//!
//! No interpolation: the time is taken between the matched track points, which
//! is what Strava documents about its own matcher too.

use crate::geo::{haversine_m, local_offset_m};

/// Default accept radius around each segment point. A GPS fix at running speed
/// moves 3-4 m per second, and consumer phones are accurate to ~10 m, so 25 m is
/// tight enough to reject the next road and loose enough to match a real pass.
pub const DEFAULT_TOLERANCE_M: f64 = 25.0;

/// A partial pass must still cover this fraction of the segment length.
const MIN_DISTANCE_FRACTION: f64 = 0.9;

#[derive(Clone, Debug, Default)]
pub struct Segment {
    pub name: String,
    /// Lat/lon pairs in order, first point first.
    pub points: Vec<(f64, f64)>,
}

#[derive(Clone, Copy, Debug)]
pub struct SegmentMatch {
    pub start_s: f64,
    pub end_s: f64,
    pub time_s: f64,
    pub distance_m: f64,
}

impl Segment {
    pub fn new(name: &str, points: Vec<(f64, f64)>) -> Segment {
        Segment {
            name: name.to_string(),
            points,
        }
    }

    /// Length along the points, metres.
    pub fn length_m(&self) -> f64 {
        let mut total = 0.0;
        for w in self.points.windows(2) {
            total += haversine_m(w[0].0, w[0].1, w[1].0, w[1].1);
        }
        total
    }

    /// `52.5,13.4,52.51,13.4` -> points. Unparseable pairs are skipped.
    pub fn parse_points(text: &str) -> Vec<(f64, f64)> {
        let nums: Vec<f64> = text
            .split(',')
            .filter_map(|n| n.trim().parse::<f64>().ok())
            .collect();
        nums.chunks_exact(2)
            .map(|c| (c[0], c[1]))
            .filter(|(lat, lon)| lat.is_finite() && lon.is_finite() && *lat != 0.0 && *lon != 0.0)
            .collect()
    }

    /// Inverse of [`Segment::parse_points`]. No spaces, so it fits one engine
    /// command (`segmatch pts:...`).
    pub fn to_point_list(&self) -> String {
        let parts: Vec<String> = self
            .points
            .iter()
            .map(|(lat, lon)| format!("{:.5},{:.5}", lat, lon))
            .collect();
        parts.join(",")
    }
}

/// Thin the track so a segment is a few hundred points, not a run.
///
/// Keeps the first and last point, and a point every `spacing_m` at least, so
/// the matched geometry stays the route the athlete ran.
pub fn downsample(points: &[(f64, f64)], spacing_m: f64, max_points: usize) -> Vec<(f64, f64)> {
    if points.len() <= 2 {
        return points.to_vec();
    }
    let spacing = spacing_m.max(1.0);
    let mut out = vec![points[0]];
    let mut since = 0.0;
    for w in points.windows(2) {
        since += haversine_m(w[0].0, w[0].1, w[1].0, w[1].1);
        if since >= spacing {
            out.push(w[1]);
            since = 0.0;
        }
        if out.len() >= max_points {
            break;
        }
    }
    let last = points[points.len() - 1];
    if out.last() != Some(&last) {
        if out.len() >= max_points {
            out.pop();
        }
        out.push(last);
    }
    out
}

/// Match `seg` against a track of `(time_ms, lat, lon, cumulative_distance_m)`.
///
/// Returns the **fastest** accepted pass, or `None` when the track never covers
/// the route.
pub fn match_track(
    track: &[(i64, f64, f64, f64)],
    seg: &Segment,
    tolerance_m: f64,
) -> Option<SegmentMatch> {
    let seg_len = seg.length_m();
    if seg.points.len() < 2 || track.len() < 2 || seg_len <= 0.0 {
        return None;
    }
    let tol = if tolerance_m.is_finite() && tolerance_m > 0.0 {
        tolerance_m
    } else {
        DEFAULT_TOLERANCE_M
    };

    // Distance along the route to each vertex, so progress is measured on the
    // path and not on the vertices: a segment may have a 2 km straight leg
    // between two points, and a run over it must still match.
    let mut cum = vec![0.0f64; seg.points.len()];
    for k in 1..seg.points.len() {
        let (lat_a, lon_a) = seg.points[k - 1];
        let (lat_b, lon_b) = seg.points[k];
        cum[k] = cum[k - 1] + haversine_m(lat_a, lon_a, lat_b, lon_b);
    }
    // How close to the end counts as the end. Short segments need a tighter
    // number, or a 30 m route would "finish" before it started.
    let end_tol = (seg_len * 0.05).clamp(5.0, 30.0);

    let mut best: Option<SegmentMatch> = None;
    for i in 0..track.len() {
        let (t_i, lat_i, lon_i, _) = track[i];
        let (lat0, lon0) = seg.points[0];
        // Start only where the athlete really is on the route.
        if haversine_m(lat_i, lon_i, lat0, lon0) > tol {
            continue;
        }
        let mut progress = 0.0f64;
        let mut leg = 0usize;
        let mut idle = 0usize;
        for j in i..track.len() {
            let (t_j, lat_j, lon_j, d_j) = track[j];
            let (px, py) = local_offset_m(lat0, lon0, lat_j, lon_j);
            let mut moved = false;
            // Only the legs around the current progress can be the nearest one.
            let last_leg = (leg + 8).min(seg.points.len() - 1);
            for k in leg..last_leg {
                let (lat_a, lon_a) = seg.points[k];
                let (lat_b, lon_b) = seg.points[k + 1];
                let (ax, ay) = local_offset_m(lat0, lon0, lat_a, lon_a);
                let (bx, by) = local_offset_m(lat0, lon0, lat_b, lon_b);
                let vx = bx - ax;
                let vy = by - ay;
                let len2 = vx * vx + vy * vy;
                if len2 <= 0.0 {
                    continue;
                }
                let t = (((px - ax) * vx + (py - ay) * vy) / len2).clamp(0.0, 1.0);
                let dx = px - (ax + t * vx);
                let dy = py - (ay + t * vy);
                if (dx * dx + dy * dy).sqrt() > tol {
                    continue;
                }
                let s = cum[k] + t * (cum[k + 1] - cum[k]);
                if s > progress {
                    progress = s;
                    leg = k;
                    moved = true;
                }
            }
            if !moved {
                idle += 1;
                // ~30 s without progress means this is not the route.
                if idle > 30 {
                    break;
                }
                continue;
            }
            idle = 0;
            if progress < seg_len - end_tol {
                continue;
            }
            let (_, _, _, d_i) = track[i];
            let covered = (d_j - d_i).abs();
            if covered >= seg_len * MIN_DISTANCE_FRACTION {
                let m = SegmentMatch {
                    start_s: (t_i - track[0].0) as f64 / 1000.0,
                    end_s: (t_j - track[0].0) as f64 / 1000.0,
                    time_s: ((t_j - t_i) as f64 / 1000.0).max(0.0),
                    distance_m: covered,
                };
                if best.map(|b| m.time_s < b.time_s).unwrap_or(true) {
                    best = Some(m);
                }
            }
            break;
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A straight north-bound track at 1 Hz, 0.0001 deg per step (~11.1 m).
    fn straight_track(steps: usize) -> Vec<(i64, f64, f64, f64)> {
        let mut track = Vec::new();
        let mut dist = 0.0;
        for i in 0..steps {
            let lat = 52.50 + i as f64 * 0.0001;
            if i > 0 {
                dist += haversine_m(52.50 + (i - 1) as f64 * 0.0001, 13.4, lat, 13.4);
            }
            track.push((i as i64 * 1000, lat, 13.4, dist));
        }
        track
    }

    fn straight_segment(from: usize, to: usize) -> Segment {
        let mut pts = Vec::new();
        for i in from..=to {
            pts.push((52.50 + i as f64 * 0.0001, 13.4));
        }
        Segment::new("test", pts)
    }

    #[test]
    fn a_pass_over_the_route_matches_and_times_the_effort() {
        let track = straight_track(401);
        let seg = straight_segment(100, 300);
        // 15 m: only the fix at the first segment point can start a match, so
        // the timing check is exact.
        let m = match_track(&track, &seg, 15.0).expect("should match");
        // 200 steps of one second each. A pass counts once it is within the end
        // tolerance (30 m here), so it can stop a few fixes early.
        assert!((190.0..=202.0).contains(&m.time_s), "time {}", m.time_s);
        // The fastest pass starts at the last fix inside the start tolerance and
        // ends inside the end tolerance, so the measured distance is short by up
        // to both of them (15 + 30 m).
        assert!((m.distance_m - seg.length_m()).abs() < 60.0, "distance {}", m.distance_m);
        assert!((m.start_s - 100.0).abs() < 2.0, "start {}", m.start_s);
    }

    #[test]
    fn a_run_on_a_parallel_street_does_not_match() {
        let mut track = straight_track(401);
        for p in track.iter_mut() {
            p.2 = 13.405; // ~340 m east
        }
        let seg = straight_segment(100, 300);
        assert!(match_track(&track, &seg, DEFAULT_TOLERANCE_M).is_none());
    }

    #[test]
    fn a_partial_pass_does_not_count() {
        let track = straight_track(401);
        // The athlete turns around half way: the segment needs 90 % coverage.
        let seg = straight_segment(100, 400);
        let mut cut: Vec<(i64, f64, f64, f64)> = track[..250].to_vec();
        let last = cut[cut.len() - 1];
        for k in 1..50 {
            let back = 52.50 + (249.0 - k as f64) * 0.0001;
            cut.push((last.0 + k as i64 * 1000, back, 13.4, last.3));
        }
        assert!(match_track(&cut, &seg, DEFAULT_TOLERANCE_M).is_none());
    }

    #[test]
    fn the_fastest_of_two_passes_wins() {
        let mut track = straight_track(201); // 0..200
        let dist_at_200 = track[200].3;
        // Second pass, twice as fast: 100 steps over the same ground.
        for k in 1..=100 {
            let lat = 52.50 + (200 - k) as f64 * 0.0001 + 0.0001 * k as f64 * 2.0;
            track.push((
                200_000 + k as i64 * 1000,
                lat,
                13.4,
                dist_at_200 + k as f64 * 22.2,
            ));
        }
        let seg = straight_segment(0, 200);
        let m = match_track(&track, &seg, DEFAULT_TOLERANCE_M).expect("should match");
        assert!(m.time_s <= 201.0, "fastest pass kept, got {}", m.time_s);
    }

    #[test]
    fn point_lists_round_trip() {
        let seg = Segment::new("x", vec![(52.5, 13.4), (52.51, 13.41)]);
        let text = seg.to_point_list();
        assert!(!text.contains(' '));
        let back = Segment::parse_points(&text);
        assert_eq!(back.len(), 2);
        assert!((back[0].0 - 52.5).abs() < 1e-6);
        assert!(Segment::parse_points("").is_empty());
        assert!(Segment::parse_points("1,2,3").len() == 1);
    }

    #[test]
    fn downsampling_keeps_the_ends_and_the_cap() {
        let track: Vec<(f64, f64)> = (0..1000)
            .map(|i| (52.50 + i as f64 * 0.0001, 13.4))
            .collect();
        let thin = downsample(&track, 50.0, 400);
        assert!(thin.len() <= 400, "len {}", thin.len());
        assert_eq!(thin[0], track[0]);
        assert_eq!(*thin.last().unwrap(), track[track.len() - 1]);
        // 50 m spacing on an 11 m step: about every fifth point.
        assert!(thin.len() > 150 && thin.len() < 260, "len {}", thin.len());
    }
}

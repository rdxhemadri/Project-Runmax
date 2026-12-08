//! Geodesy helpers.
//!
//! A spherical haversine is plenty for a run: the error against WGS-84 at
//! running distances is < 0.5 %, far below GPS noise. Avoiding a full Vincenty
//! solve saves both code size and cycles on low-end devices.

pub const EARTH_RADIUS_M: f64 = 6_371_008.8;

/// Great-circle distance in metres between two WGS-84 points.
#[inline]
pub fn haversine_m(lat1: f64, lon1: f64, lat2: f64, lon2: f64) -> f64 {
    let phi1 = lat1.to_radians();
    let phi2 = lat2.to_radians();
    let dphi = (lat2 - lat1).to_radians();
    let dlambda = (lon2 - lon1).to_radians();
    let a = (dphi * 0.5).sin().powi(2)
        + phi1.cos() * phi2.cos() * (dlambda * 0.5).sin().powi(2);
    2.0 * EARTH_RADIUS_M * a.sqrt().atan2((1.0 - a).sqrt())
}

/// Initial bearing in degrees (0 = north), used for direction-change checks
/// that reject GPS spikes which "move" sideways faster than physically possible.
#[inline]
pub fn bearing_deg(lat1: f64, lon1: f64, lat2: f64, lon2: f64) -> f64 {
    let phi1 = lat1.to_radians();
    let phi2 = lat2.to_radians();
    let dl = (lon2 - lon1).to_radians();
    let y = dl.sin() * phi2.cos();
    let x = phi1.cos() * phi2.sin() - phi1.sin() * phi2.cos() * dl.cos();
    let mut b = y.atan2(x).to_degrees();
    if b < 0.0 {
        b += 360.0;
    }
    b
}

/// Smallest absolute angle between two bearings, 0..=180 degrees.
#[inline]
pub fn angle_diff_deg(a: f64, b: f64) -> f64 {
    let mut d = (a - b).abs() % 360.0;
    if d > 180.0 {
        d = 360.0 - d;
    }
    d
}

/// Local east/north offset in metres from an origin (equirectangular
/// approximation, valid to a few km and far cheaper than per-fix projection).
#[inline]
pub fn local_offset_m(lat0: f64, lon0: f64, lat: f64, lon: f64) -> (f64, f64) {
    let east = (lon - lon0).to_radians() * lat0.to_radians().cos() * EARTH_RADIUS_M;
    let north = (lat - lat0).to_radians() * EARTH_RADIUS_M;
    (east, north)
}

/// Distance from a point to a line segment, in metres. Used by the coach to
/// decide whether the athlete has left a planned route (off-route alert).
pub fn point_to_segment_m(
    p: (f64, f64),
    a: (f64, f64),
    b: (f64, f64),
) -> f64 {
    let (px, py) = p;
    let (ax, ay) = a;
    let (bx, by) = b;
    let dx = bx - ax;
    let dy = by - ay;
    let len2 = dx * dx + dy * dy;
    if len2 <= f64::EPSILON {
        return ((px - ax).powi(2) + (py - ay).powi(2)).sqrt();
    }
    let t = (((px - ax) * dx + (py - ay) * dy) / len2).clamp(0.0, 1.0);
    let cx = ax + t * dx;
    let cy = ay + t * dy;
    ((px - cx).powi(2) + (py - cy).powi(2)).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_distance_paris_london() {
        // Paris -> London is ~343.5 km.
        let d = haversine_m(48.8566, 2.3522, 51.5074, -0.1278);
        assert!((d - 343_500.0).abs() < 3_000.0, "got {d}");
    }

    #[test]
    fn short_distance_is_linear() {
        // 0.001 deg of latitude is ~111.19 m.
        let d = haversine_m(51.0, 0.0, 51.001, 0.0);
        assert!((d - 111.19).abs() < 0.5, "got {d}");
    }

    #[test]
    fn bearing_and_angles() {
        let b = bearing_deg(0.0, 0.0, 1.0, 0.0);
        assert!((b - 0.0).abs() < 0.01);
        assert!((angle_diff_deg(350.0, 10.0) - 20.0).abs() < 1e-9);
        assert!((angle_diff_deg(10.0, 350.0) - 20.0).abs() < 1e-9);
        assert!((angle_diff_deg(0.0, 180.0) - 180.0).abs() < 1e-9);
    }

    #[test]
    fn offset_round_trip() {
        let (e, n) = local_offset_m(51.0, 0.0, 51.001, 0.001);
        assert!(n > 110.0 && n < 112.0);
        assert!(e > 69.0 && e < 71.0);
    }

    #[test]
    fn segment_distance() {
        assert!((point_to_segment_m((0.0, 5.0), (0.0, 0.0), (10.0, 0.0)) - 5.0).abs() < 1e-9);
        assert!((point_to_segment_m((-3.0, 0.0), (0.0, 0.0), (10.0, 0.0)) - 3.0).abs() < 1e-9);
    }
}

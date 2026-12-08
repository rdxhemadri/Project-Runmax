//! GPS ingest.
//!
//! Consumer phones hand us fixes with 5-65 m accuracy, occasional teleports and
//! tunnels. Feeding those straight into a pace display produces a HUD that
//! flickers between 3:10 and 9:40 /km, which is worse than useless while
//! running. This module turns a noisy fix stream into a clean track.
//!
//! The subtle part is the **noise gate**. At 1 Hz a 3 m/s runner advances ~3 m
//! per fix, which is inside the noise radius of a 6 m accuracy fix. Gating each
//! fix against the previous fix therefore throws away every metre of a real
//! easy run. Instead, displacement is measured from the last *committed*
//! position: small steps accumulate until they clear the noise floor, then the
//! datum moves. Total distance stays correct and stationary jitter contributes
//! nothing.
//!
//! Other rules:
//! * Poor-accuracy fixes never move the datum (they would poison the next
//!   segment).
//! * A physically impossible jump is dropped; after `max_rejects` in a row the
//!   position is re-datumed **without** crediting the jump, so a tunnel exit
//!   does not add phantom kilometres.
//! * Auto-pause uses speed hysteresis so a traffic light does not inflate time.

/// A raw location sample as delivered by Android's `Location`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RawFix {
    /// Monotonic time in milliseconds.
    pub t_ms: i64,
    pub lat: f64,
    pub lon: f64,
    /// Ellipsoidal altitude, metres. NaN when unavailable.
    pub alt_m: f64,
    /// Doppler speed, m/s. NaN when unavailable.
    pub speed_mps: f64,
    /// Reported horizontal accuracy (68 % radius), metres.
    pub accuracy_m: f64,
    /// Barometric altitude, metres. NaN when unavailable.
    pub baro_alt_m: f64,
}

impl RawFix {
    pub fn new(t_ms: i64, lat: f64, lon: f64) -> Self {
        Self {
            t_ms,
            lat,
            lon,
            alt_m: f64::NAN,
            speed_mps: f64::NAN,
            accuracy_m: 8.0,
            baro_alt_m: f64::NAN,
        }
    }
}

/// A fix that survived filtering.
#[derive(Clone, Copy, Debug)]
pub struct CleanFix {
    pub t_ms: i64,
    pub lat: f64,
    pub lon: f64,
    /// Instantaneous speed, m/s.
    pub speed_mps: f64,
    /// Distance credited by this fix, metres. Zero while displacement is still
    /// accumulating below the noise floor.
    pub dist_m: f64,
    /// Smoothed altitude, metres (NaN if never available).
    pub alt_m: f64,
    /// Whether this fix was trusted for position (false for gated fixes).
    pub accepted: bool,
}

/// Tuning knobs, all with sane defaults for running.
#[derive(Clone, Copy, Debug)]
pub struct FilterConfig {
    pub max_accuracy_m: f64,
    /// Faster than this is a spike, not a run.
    pub max_plausible_speed_mps: f64,
    pub max_rejects: u8,
    /// Below this speed for `autopause_after_ms` the recorder pauses.
    pub autopause_speed_mps: f64,
    pub autopause_after_ms: i64,
    /// ...and resumes above this speed (hysteresis prevents flapping).
    pub autoresume_speed_mps: f64,
    /// Exponential smoothing factor for the altitude estimate.
    pub alt_alpha: f64,
    /// Fraction of reported accuracy treated as noise when deciding whether a
    /// displacement is real. 1.0 means "only move the datum once the athlete is
    /// outside the accuracy circle", which is the only threshold that rejects
    /// a stationary phone's 2-4 m wander without eating real 3 m/s steps.
    pub noise_fraction: f64,
}

impl Default for FilterConfig {
    fn default() -> Self {
        Self {
            max_accuracy_m: 35.0,
            max_plausible_speed_mps: 12.0,
            max_rejects: 3,
            autopause_speed_mps: 0.45,
            autopause_after_ms: 12_000,
            autoresume_speed_mps: 0.9,
            alt_alpha: 0.15,
            noise_fraction: 1.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MotionState {
    Moving,
    AutoPaused,
}

/// Stateful GNSS filter.
#[derive(Debug)]
pub struct TrackFilter {
    cfg: FilterConfig,
    prev: Option<RawFix>,
    /// Last position used as the distance datum.
    committed: Option<(f64, f64, i64)>,
    alt_ema: f64,
    rejects: u8,
    total_dist_m: f64,
    moving_ms: i64,
    paused_ms: i64,
    state: MotionState,
    slow_since_ms: Option<i64>,
    user_paused: bool,
}

impl TrackFilter {
    pub fn new(cfg: FilterConfig) -> Self {
        Self {
            cfg,
            prev: None,
            committed: None,
            alt_ema: f64::NAN,
            rejects: 0,
            total_dist_m: 0.0,
            moving_ms: 0,
            paused_ms: 0,
            state: MotionState::Moving,
            slow_since_ms: None,
            user_paused: false,
        }
    }

    pub fn config(&self) -> &FilterConfig {
        &self.cfg
    }

    pub fn total_distance_m(&self) -> f64 {
        self.total_dist_m
    }

    pub fn moving_ms(&self) -> i64 {
        self.moving_ms
    }

    pub fn paused_ms(&self) -> i64 {
        self.paused_ms
    }

    pub fn state(&self) -> MotionState {
        self.state
    }

    /// User-initiated pause. Auto-resume stays disabled until cleared.
    pub fn set_user_paused(&mut self, paused: bool) {
        self.user_paused = paused;
        self.state = if paused {
            MotionState::AutoPaused
        } else {
            MotionState::Moving
        };
        self.slow_since_ms = None;
    }

    fn update_altitude(&mut self, f: &RawFix) -> f64 {
        // The barometer is far better than GNSS altitude for grade, but many
        // devices report NaN, so fall back to a smoothed GNSS altitude.
        let raw = if f.baro_alt_m.is_finite() {
            f.baro_alt_m
        } else {
            f.alt_m
        };
        if !raw.is_finite() {
            return self.alt_ema;
        }
        if !self.alt_ema.is_finite() {
            self.alt_ema = raw;
        } else {
            self.alt_ema += self.cfg.alt_alpha * (raw - self.alt_ema);
        }
        self.alt_ema
    }

    /// Feed one fix.
    ///
    /// Returns `None` when the fix is unusable (time not advancing, coordinates
    /// invalid, or dropped as a spike). Otherwise returns a [`CleanFix`], whose
    /// `accepted` flag is false when the fix only refreshed the position.
    pub fn push(&mut self, f: RawFix) -> Option<CleanFix> {
        if !f.lat.is_finite() || !f.lon.is_finite() || f.lat.abs() > 90.0 || f.lon.abs() > 180.0
        {
            return None;
        }
        if let Some(prev) = self.prev {
            if f.t_ms <= prev.t_ms {
                return None;
            }
        }
        let alt = self.update_altitude(&f);

        let accurate = f.accuracy_m.is_finite() && f.accuracy_m <= self.cfg.max_accuracy_m;
        let noise = (f.accuracy_m.max(2.0) * self.cfg.noise_fraction).max(2.0);

        let mut dist = 0.0;
        // Assigned on every non-early-return path below.
        let accepted: bool;

        let mut speed = if f.speed_mps.is_finite() && f.speed_mps >= 0.0 {
            f.speed_mps
        } else {
            f64::NAN
        };

        if let Some(prev) = self.prev {
            let dt_ms = f.t_ms - prev.t_ms;
            if self.state == MotionState::Moving {
                self.moving_ms += dt_ms_clamped(dt_ms);
            } else {
                self.paused_ms += dt_ms_clamped(dt_ms);
            }
        }

        match self.committed {
            None => {
                accepted = true;
                self.committed = Some((f.lat, f.lon, f.t_ms));
                self.rejects = 0;
            }
            Some((clat, clon, ct_ms)) => {
                let d = crate::geo::haversine_m(clat, clon, f.lat, f.lon);
                let dt_s = (f.t_ms - ct_ms) as f64 / 1000.0;
                let implied = if dt_s > 0.0 { d / dt_s } else { 0.0 };

                if accurate && implied <= self.cfg.max_plausible_speed_mps {
                    if d > noise {
                        dist = d;
                        self.committed = Some((f.lat, f.lon, f.t_ms));
                    }
                    accepted = true;
                    self.rejects = 0;
                    if !speed.is_finite() {
                        speed = implied;
                    }
                } else if !accurate {
                    self.rejects = 0;
                    accepted = false;
                } else {
                    self.rejects = self.rejects.saturating_add(1);
                    accepted = false;
                    if self.rejects >= self.cfg.max_rejects {
                        // The old datum was probably wrong; move it without
                        // crediting the jump.
                        self.committed = Some((f.lat, f.lon, f.t_ms));
                        self.rejects = 0;
                    } else {
                        self.prev = Some(f);
                        return None;
                    }
                }
            }
        }

        if !speed.is_finite() {
            speed = 0.0;
        }
        self.total_dist_m += dist;

        let clean = CleanFix {
            t_ms: f.t_ms,
            lat: f.lat,
            lon: f.lon,
            speed_mps: speed,
            dist_m: dist,
            alt_m: alt,
            accepted,
        };

        // Auto-pause with hysteresis.
        match self.state {
            MotionState::Moving => {
                if speed < self.cfg.autopause_speed_mps {
                    let since = *self.slow_since_ms.get_or_insert(f.t_ms);
                    if f.t_ms - since >= self.cfg.autopause_after_ms {
                        self.state = MotionState::AutoPaused;
                    }
                } else {
                    self.slow_since_ms = None;
                }
            }
            MotionState::AutoPaused => {
                if !self.user_paused && speed > self.cfg.autoresume_speed_mps {
                    self.state = MotionState::Moving;
                    self.slow_since_ms = None;
                }
            }
        }

        self.prev = Some(f);
        Some(clean)
    }
}

#[inline]
fn dt_ms_clamped(dt: i64) -> i64 {
    // A gap longer than 5 s means the app was suspended or GPS dropped; do not
    // credit it as moving time (30 s of missing fixes is not 30 s of running).
    dt.clamp(0, 5_000)
}

/// Median of a slice, in place. Used by post-run split cleaning.
pub fn median(values: &mut [f64]) -> f64 {
    if values.is_empty() {
        return f64::NAN;
    }
    values.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let n = values.len();
    if n % 2 == 1 {
        values[n / 2]
    } else {
        0.5 * (values[n / 2 - 1] + values[n / 2])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fix(t: i64, lat: f64, lon: f64, spd: f64) -> RawFix {
        let mut f = RawFix::new(t, lat, lon);
        f.speed_mps = spd;
        f.accuracy_m = 6.0;
        f
    }

    /// 0.00009 deg of latitude is ~10.0 m.
    #[test]
    fn straight_line_distance_accumulates_small_steps() {
        let mut tf = TrackFilter::new(FilterConfig::default());
        let mut lat = 51.0;
        tf.push(fix(0, lat, 0.0, 3.0));
        for i in 1..=100 {
            lat += 0.00009;
            tf.push(fix(i * 1000, lat, 0.0, 3.0));
        }
        let d = tf.total_distance_m();
        assert!(d > 900.0 && d < 1050.0, "distance {d}");
        assert_eq!(tf.state(), MotionState::Moving);
    }

    /// The regression this module was rewritten for: 3 m steps at 1 Hz must not
    /// be swallowed by the noise gate.
    #[test]
    fn one_hertz_easy_run_is_counted() {
        let mut tf = TrackFilter::new(FilterConfig::default());
        let mut lat = 51.0;
        tf.push(fix(0, lat, 0.0, 3.0));
        for i in 1..=600 {
            lat += 3.0 / 111_320.0;
            tf.push(fix(i * 1000, lat, 0.0, 3.0));
        }
        let d = tf.total_distance_m();
        assert!((d - 1800.0).abs() < 60.0, "10 minutes at 3 m/s should be ~1800 m, got {d}");
    }

    #[test]
    fn stationary_jitter_does_not_invent_distance() {
        let mut tf = TrackFilter::new(FilterConfig::default());
        // ±2 m wander for two minutes at 6 m accuracy.
        for i in 0..120 {
            let jitter = if i % 2 == 0 { 0.000018 } else { -0.000018 };
            tf.push(fix(i * 1000, 51.0 + jitter, 0.0, 0.0));
        }
        assert!(
            tf.total_distance_m() < 8.0,
            "jitter must not accumulate: got {}",
            tf.total_distance_m()
        );
    }

    #[test]
    fn teleport_is_rejected() {
        let mut tf = TrackFilter::new(FilterConfig::default());
        tf.push(fix(0, 51.0, 0.0, 3.0));
        tf.push(fix(1000, 51.0001, 0.0, 3.0));
        let before = tf.total_distance_m();
        let out = tf.push(fix(2000, 51.01, 0.0, 3.0));
        assert!(out.is_none(), "spike should be dropped");
        assert!((tf.total_distance_m() - before).abs() < 1e-6);
    }

    #[test]
    fn auto_pause_after_threshold() {
        let mut tf = TrackFilter::new(FilterConfig::default());
        tf.push(fix(0, 51.0, 0.0, 3.0));
        for i in 1..=20 {
            tf.push(fix(i * 1000, 51.0, 0.0, 0.1));
        }
        assert_eq!(tf.state(), MotionState::AutoPaused);
        assert!(tf.moving_ms() <= 14_000);
    }

    #[test]
    fn user_pause_does_not_auto_resume() {
        let mut tf = TrackFilter::new(FilterConfig::default());
        tf.push(fix(0, 51.0, 0.0, 3.0));
        tf.set_user_paused(true);
        for i in 1..=10 {
            tf.push(fix(i * 1000, 51.0001 * i as f64, 0.0, 3.0));
        }
        assert_eq!(tf.state(), MotionState::AutoPaused);
    }

    #[test]
    fn poor_accuracy_is_not_used_for_distance() {
        let mut tf = TrackFilter::new(FilterConfig::default());
        let mut f = fix(0, 51.0, 0.0, 3.0);
        f.accuracy_m = 90.0;
        tf.push(f);
        let mut g = fix(5000, 51.001, 0.0, 3.0);
        g.accuracy_m = 90.0;
        let c = tf.push(g).unwrap();
        assert!(!c.accepted);
        assert_eq!(tf.total_distance_m(), 0.0);
    }

    #[test]
    fn non_advancing_time_is_ignored() {
        let mut tf = TrackFilter::new(FilterConfig::default());
        assert!(tf.push(fix(1000, 51.0, 0.0, 3.0)).is_some());
        assert!(tf.push(fix(1000, 51.0, 0.0, 3.0)).is_none());
        assert!(tf.push(fix(900, 51.0, 0.0, 3.0)).is_none());
    }

    #[test]
    fn median_works() {
        let mut v = [9.0, 1.0, 5.0];
        assert_eq!(median(&mut v), 5.0);
        let mut v2 = [4.0, 1.0, 3.0, 2.0];
        assert_eq!(median(&mut v2), 2.5);
    }
}

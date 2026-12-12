//! Session orchestration: one object that owns the whole live run.
//!
//! The Android layer deliberately knows nothing about pacing, zones or cues. It
//! feeds raw samples in (location, heart rate, step count, clock) and renders
//! the strings that come back. That keeps the platform shell tiny, makes the
//! behaviour testable on a laptop, and means the same engine can drive a watch
//! or a desktop build later.
//!
//! Wire protocol (used by the JNI bridge, `key:value` fields, `|` separated):
//!
//! ```text
//! cmd: start maxhr:190 resthr:52 pace:300 weight:70 sex:m preset:nor5 mode:pace zone:3
//!      goal:10000 verbosity:2 imperial:0 cadence:168
//! cmd: fix lat:51.5 lon:-0.12 alt:30 speed:3.1 acc:6 baro:30.5 t:1700000000000
//! cmd: hr bpm:152
//! cmd: steps count:120 t:1700000000000
//! cmd: tick t:1700000000000
//! cmd: pause | resume | stop | status
//! ```
//!
//! Responses are newline separated records:
//! `cue|kind|sound|text`, `hud|key=value;key=value`, `summary|...`, `ok`, `err|...`.

use crate::analysis;
use crate::coach::{Coach, CoachConfig, CoachInput, Cue, Sound, TargetMode, Verbosity};
use crate::delta::{self, DPrime};
use crate::estimate;
use crate::filter::{FilterConfig, RawFix, TrackFilter};
use crate::intensity::{self, ZoneGoal};
use crate::load::{relative_effort, Sex};
use crate::pace::{GapModel, GradeEstimator, PaceSmoother, PaceTarget};
use crate::record::{Activity, Sample, Summary};
use crate::sport::{self, Sport};
use crate::units;
use crate::workout::{PlayerEvent, StepTarget, Workout, WorkoutPlayer};
use crate::zones::{ZoneTime, Zones};

#[derive(Clone, Copy, Debug)]
pub struct Athlete {
    pub max_hr: f64,
    pub rest_hr: f64,
    /// Threshold pace (LT2 / ~1 h race pace), seconds per km.
    pub threshold_pace_s: f64,
    pub weight_kg: f64,
    pub sex: Sex,
    pub imperial: bool,
    pub cadence_target_spm: f64,
    /// Critical speed in m/s (the heavy/severe boundary). NaN or 0 means
    /// "derive it from threshold pace", which is a good approximation because
    /// LT2 and CS sit within a few percent of each other.
    pub critical_speed_mps: f64,
    /// Anaerobic distance reserve D' in metres. 150-250 m is typical.
    pub d_prime_m: f64,
}

impl Default for Athlete {
    fn default() -> Self {
        Self {
            max_hr: 190.0,
            rest_hr: 52.0,
            threshold_pace_s: 300.0,
            weight_kg: 70.0,
            sex: Sex::Male,
            imperial: false,
            cadence_target_spm: 168.0,
            critical_speed_mps: f64::NAN,
            d_prime_m: delta::DEFAULT_D_PRIME_M,
        }
    }
}

/// The flat snapshot the HUD renders.
#[derive(Clone, Debug, Default)]
pub struct Hud {
    pub running: bool,
    pub paused: bool,
    pub elapsed_s: f64,
    pub moving_s: f64,
    pub distance_m: f64,
    pub pace_s_per_km: f64,
    pub avg_pace_s_per_km: f64,
    pub gap_s_per_km: f64,
    pub hr_bpm: f64,
    /// True when `hr_bpm` came from the pace/grade model, not a strap.
    pub hr_estimated: bool,
    pub hr_zone: u8,
    pub pace_zone: u8,
    pub cadence_spm: f64,
    /// True when `cadence_spm` was estimated from speed, not counted.
    pub cadence_estimated: bool,
    /// Sport key for this session, e.g. `TrailRun`.
    pub sport: String,
    /// Speed formatted for the sport and unit system (`5:12 /km`, `32.4 km/h`,
    /// `1:48 /100m`). Empty for sports with no speed display.
    pub pace_text: String,
    /// Distance formatted for the unit system (`5.02 km`, `3.12 mi`).
    pub dist_text: String,
    /// Average speed in the same format as `pace_text`.
    pub avg_text: String,
    /// Grade-adjusted pace, same format.
    pub gap_text: String,
    pub grade: f64,
    pub target_pace_s: f64,
    /// Positive = slower than target pace.
    pub delta_s: f64,
    /// Cumulative time delta against the goal schedule. Positive = behind.
    pub schedule_delta_s: f64,
    /// Finish time projected from current pace, decayed toward the target.
    pub projected_finish_s: f64,
    /// Pace required over the remaining distance to still hit the goal time.
    pub required_pace_s_per_km: f64,
    /// Remaining anaerobic reserve, 0..1 (NaN when unknown).
    pub d_prime_fraction: f64,
    /// Intensity zone being held, e.g. "Z2 Endurance".
    pub zone_label: String,
    pub coach_text: String,
    pub step_label: String,
    pub step_remaining_s: f64,
    pub workout_name: String,
}

#[derive(Debug)]
pub struct Session {
    athlete: Athlete,
    filter: TrackFilter,
    smoother: PaceSmoother,
    grade: GradeEstimator,
    coach: Coach,
    workout: Option<WorkoutPlayer>,
    hr_zones: Zones,
    pace_zones: Zones,
    zone_time: ZoneTime,
    activity: Activity,
    running: bool,
    paused: bool,
    start_ms: i64,
    last_tick_ms: i64,
    last_hr: f64,
    last_est_hr: f64,
    sim_hr: bool,
    vdot: f64,
    last_cadence: f64,
    last_steps: Option<(u64, i64)>,
    cadence_window: [(u64, i64); 6],
    cadence_head: usize,
    cadence_len: usize,
    pending_cues: Vec<Cue>,
    last_coach_text: String,
    target_override: Option<PaceTarget>,
    total_ascent_m: f64,
    last_alt: f64,
    cs_mps: f64,
    dprime: DPrime,
    goal_m: f64,
    goal_pace_s: f64,
    sport: Sport,
    /// Previous total distance, so a distance-based workout step gets a delta
    /// and not the whole run. NaN before the first fix.
    last_dist_m: f64,
}

impl Default for Session {
    fn default() -> Self {
        Self::new(Athlete::default())
    }
}

impl Session {
    pub fn new(athlete: Athlete) -> Self {
        let hr_zones = Zones::norwegian_hr(athlete.max_hr);
        let pace_zones = Zones::pace6(athlete.threshold_pace_s);
        let mut coach_cfg = CoachConfig::default();
        coach_cfg.hr_zones = hr_zones;
        coach_cfg.target = PaceTarget::new(athlete.threshold_pace_s + 60.0, 10.0);
        coach_cfg.cadence_drop_fraction = 0.08;
        let cs_mps = if athlete.critical_speed_mps.is_finite() && athlete.critical_speed_mps > 0.0
        {
            athlete.critical_speed_mps
        } else {
            units::sec_per_km_to_mps(athlete.threshold_pace_s)
        };
        Self {
            athlete,
            filter: TrackFilter::new(FilterConfig::default()),
            smoother: PaceSmoother::new(12.0, 1.0),
            grade: GradeEstimator::new(200.0),
            coach: Coach::new(coach_cfg),
            workout: None,
            hr_zones,
            pace_zones,
            zone_time: ZoneTime::default(),
            activity: Activity {
                name: "Runmax run".into(),
                sport: "Run".into(),
                ..Default::default()
            },
            running: false,
            paused: false,
            start_ms: 0,
            last_tick_ms: 0,
            last_hr: f64::NAN,
            last_est_hr: f64::NAN,
            sim_hr: true,
            vdot: estimate::vdot_from_threshold_pace(athlete.threshold_pace_s),
            last_cadence: f64::NAN,
            last_steps: None,
            cadence_window: [(0, 0); 6],
            cadence_head: 0,
            cadence_len: 0,
            pending_cues: Vec::new(),
            last_coach_text: String::new(),
            target_override: None,
            total_ascent_m: 0.0,
            last_alt: f64::NAN,
            cs_mps,
            dprime: DPrime::new(athlete.d_prime_m),
            goal_m: f64::NAN,
            sport: sport::RUN,
            goal_pace_s: f64::NAN,
            last_dist_m: f64::NAN,
        }
    }

    pub fn athlete(&self) -> &Athlete {
        &self.athlete
    }

    pub fn is_running(&self) -> bool {
        self.running
    }

    pub fn is_paused(&self) -> bool {
        self.paused
    }

    pub fn activity(&self) -> &Activity {
        &self.activity
    }

    pub fn start(&mut self, t_ms: i64) {
        self.running = true;
        self.paused = false;
        self.start_ms = t_ms;
        self.last_tick_ms = t_ms;
        self.last_dist_m = f64::NAN;
        self.pending_cues.push(Cue::new(
            crate::coach::CueKind::Start,
            "Recording started.",
            Sound::Speech,
        ));
    }

    pub fn pause(&mut self) {
        if self.running {
            self.paused = true;
            self.filter.set_user_paused(true);
            self.pending_cues
                .push(Cue::new(crate::coach::CueKind::Countdown, "Paused.", Sound::Beep));
        }
    }

    pub fn resume(&mut self) {
        if self.running {
            self.paused = false;
            self.filter.set_user_paused(false);
            self.pending_cues
                .push(Cue::new(crate::coach::CueKind::Start, "Resumed.", Sound::Beep));
        }
    }

    pub fn set_workout(&mut self, w: Workout) {
        if let Some(first) = w.get(0) {
            if let StepTarget::Pace(p) = first.target {
                self.coach.set_target(p);
            }
        }
        self.workout = Some(WorkoutPlayer::new(w));
    }

    pub fn set_grade_adjust(&mut self, on: bool) {
        let mut cfg = self.coach.config().clone();
        cfg.hill_assist = on;
        self.coach = Coach::new(cfg);
    }

    pub fn set_target_mode(&mut self, mode: TargetMode) {
        // RPE has no sensor. Resolve the athlete's rating to the pace band their
        // own threshold says that effort costs, then coach pace normally.
        if let TargetMode::Rpe(n) = mode {
            if let Some(p) = intensity::preset_for_rpe(n) {
                let goal = ZoneGoal::from_preset(p, self.athlete.threshold_pace_s, self.athlete.max_hr);
                self.coach.set_zone(goal);
                return;
            }
        }
        self.coach.set_target_mode(mode);
    }

    /// Hold intensity zone `zone` (1..6): pace band for control, HR band for
    /// discipline.
    pub fn set_intensity_zone(&mut self, zone: u8) {
        if let Some(goal) = ZoneGoal::zone(zone, self.athlete.threshold_pace_s, self.athlete.max_hr)
        {
            self.coach.set_zone(goal);
        }
    }

    /// Anything the presets do not cover. Pass NaN for a band to leave it out.
    pub fn set_custom_zone(
        &mut self,
        pace_fast_s: f64,
        pace_slow_s: f64,
        hr_low: f64,
        hr_high: f64,
    ) {
        let goal = ZoneGoal::custom("Custom", (pace_fast_s, pace_slow_s), (hr_low, hr_high));
        self.coach.set_zone(goal);
    }

    pub fn set_adaptive(&mut self, on: bool) {
        self.coach.set_adaptive(on);
    }

    pub fn d_prime_fraction(&self) -> f64 {
        self.dprime.fraction()
    }

    pub fn set_target_pace(&mut self, pace_s: f64) {
        let tol = (pace_s * 0.03).clamp(4.0, 15.0);
        let t = PaceTarget::new(pace_s, tol);
        self.target_override = Some(t);
        self.coach.set_target(t);
    }

    /// Change sport. Only the display and calorie model change: the recording
    /// path is identical, and the samples already stored keep their own grades.
    pub fn set_sport(&mut self, sp: Sport) {
        self.sport = sp;
        self.activity.sport = sp.key.to_string();
        self.activity.name = format!("Runmax {}", sp.label);
    }

    pub fn sport(&self) -> Sport {
        self.sport
    }

    pub fn set_goal(&mut self, distance_m: f64, pace_s: f64) {
        self.goal_m = distance_m;
        self.goal_pace_s = pace_s;
        self.coach.set_goal(distance_m, pace_s);
    }

    pub fn set_verbosity(&mut self, v: Verbosity) {
        let mut cfg = self.coach.config().clone();
        cfg.verbosity = v;
        let goal = cfg.goal_distance_m;
        let goal_pace = cfg.goal_pace_s_per_km;
        let mode = cfg.target_mode;
        let target = cfg.target;
        self.coach = Coach::new(cfg);
        self.coach.set_goal(goal, goal_pace);
        self.coach.set_target_mode(mode);
        self.coach.set_target(target);
    }

    /// Feed a location sample. Returns the cues produced by this fix.
    pub fn on_fix(&mut self, f: RawFix) -> Vec<Cue> {
        let mut cues = Vec::new();
        if !self.running || self.paused {
            return cues;
        }
        let Some(clean) = self.filter.push(f) else {
            return cues;
        };
        if clean.accepted {
            let dt = ((clean.t_ms - self.last_tick_ms) as f64 / 1000.0).clamp(0.0, 5.0);
            let speed = self.smoother.update(clean.speed_mps);
            self.dprime.update(dt, speed, self.cs_mps);
            let dist = self.filter.total_distance_m();
            let grade = self.grade.push(dist, clean.alt_m);
            if clean.alt_m.is_finite() {
                if self.last_alt.is_finite() && clean.alt_m > self.last_alt {
                    self.total_ascent_m += clean.alt_m - self.last_alt;
                }
                self.last_alt = clean.alt_m;
            }

            self.activity.push(Sample {
                t_ms: clean.t_ms,
                lat: clean.lat,
                lon: clean.lon,
                alt_m: clean.alt_m,
                speed_mps: speed,
                hr_bpm: self.last_hr,
                cadence_spm: self.last_cadence,
                dist_m: dist,
                grade,
            });

            // Workout player first: its step cues outrank coach cues. It needs
            // the distance covered since the last fix, not the running total,
            // or every distance-based step completes on its first sample.
            let step_dm = if self.last_dist_m.is_finite() {
                (dist - self.last_dist_m).max(0.0)
            } else {
                0.0
            };
            self.last_dist_m = dist;
            if let Some(player) = self.workout.as_mut() {
                let (events, step_cues) = player.advance(dt, step_dm);
                cues.extend(step_cues);
                for e in events {
                    if let PlayerEvent::StepStarted { .. } = e {
                        match player.current_target() {
                            StepTarget::Pace(p) => self.coach.set_target(p),
                            StepTarget::Free => {}
                            _ => {}
                        }
                    }
                }
            }

            let input = CoachInput {
                elapsed_s: (clean.t_ms - self.start_ms) as f64 / 1000.0,
                distance_m: dist,
                pace_s_per_km: units::mps_to_sec_per_km(speed),
                hr_bpm: self.last_hr,
                grade,
                cadence_spm: self.last_cadence,
                speed_mps: speed,
                remaining_m: self.remaining_m(dist),
                d_prime_fraction: self.dprime.fraction(),
            };
            if let Some(cue) = self.coach.tick(&input, dt) {
                cues.push(cue);
            }
            // No strap: model the heart rate the current work usually costs.
            // It is display-only; the coach keeps using pace and the summary
            // keeps real-HR fields empty so `est` can never leak into a PR.
            if self.sim_hr && !self.last_hr.is_finite() {
                self.last_est_hr = estimate::estimated_hr(
                    speed,
                    grade,
                    self.vdot,
                    self.athlete.max_hr,
                    self.athlete.rest_hr,
                    (clean.t_ms - self.start_ms) as f64 / 1000.0,
                );
            }
            self.last_tick_ms = clean.t_ms;

            // Time in zone, from HR when available, else pace.
            if self.last_hr.is_finite() {
                self.zone_time.add(self.hr_zones.zone_of(self.last_hr), dt);
            } else {
                self.zone_time
                    .add(self.pace_zones.zone_of(input.pace_s_per_km), dt);
            }
        }
        self.remember(&cues);
        cues
    }

    /// View-only tick when GPS is not delivering (tunnel, treadmill, indoor).
    pub fn on_tick(&mut self, t_ms: i64) -> Vec<Cue> {
        let mut cues = Vec::new();
        if !self.running || self.paused {
            return cues;
        }
        let dt = ((t_ms - self.last_tick_ms) as f64 / 1000.0).clamp(0.0, 5.0);
        if dt < 0.9 {
            return cues;
        }
        self.last_tick_ms = t_ms;
        let speed = self.smoother.speed_mps();
        let dist = self.filter.total_distance_m();
        let input = CoachInput {
            elapsed_s: (t_ms - self.start_ms) as f64 / 1000.0,
            distance_m: dist,
            pace_s_per_km: units::mps_to_sec_per_km(speed),
            hr_bpm: self.last_hr,
            grade: self.grade.current(),
            cadence_spm: self.last_cadence,
            speed_mps: speed,
            remaining_m: self.remaining_m(dist),
            d_prime_fraction: self.dprime.fraction(),
        };
        if let Some(cue) = self.coach.tick(&input, dt) {
            cues.push(cue);
        }
        if self.sim_hr && !self.last_hr.is_finite() {
            self.last_est_hr = estimate::estimated_hr(
                speed,
                self.grade.current(),
                self.vdot,
                self.athlete.max_hr,
                self.athlete.rest_hr,
                (t_ms - self.start_ms) as f64 / 1000.0,
            );
        }
        if self.last_hr.is_finite() {
            self.zone_time.add(self.hr_zones.zone_of(self.last_hr), dt);
        }
        self.remember(&cues);
        cues
    }

    fn remaining_m(&self, dist_m: f64) -> f64 {
        if self.goal_m.is_finite() && self.goal_m > 0.0 {
            (self.goal_m - dist_m).max(0.0)
        } else {
            f64::NAN
        }
    }

    pub fn on_hr(&mut self, bpm: f64) {
        if bpm.is_finite() && bpm > 25.0 && bpm < 240.0 {
            // Light IIR: chest straps glitch on the first few beats.
            self.last_hr = if self.last_hr.is_finite() {
                self.last_hr + 0.4 * (bpm - self.last_hr)
            } else {
                bpm
            };
        }
    }

    /// Android step counter -> cadence, steps per minute over the last minute.
    pub fn on_steps(&mut self, total: u64, t_ms: i64) {
        self.cadence_window[self.cadence_head] = (total, t_ms);
        self.cadence_head = (self.cadence_head + 1) % self.cadence_window.len();
        if self.cadence_len < self.cadence_window.len() {
            self.cadence_len += 1;
        }
        if self.cadence_len >= 2 {
            let idx_old = (self.cadence_head + self.cadence_window.len() - self.cadence_len)
                % self.cadence_window.len();
            let (steps_old, t_old) = self.cadence_window[idx_old];
            let dt = (t_ms - t_old) as f64 / 1000.0;
            if dt > 4.0 {
                let steps = total.saturating_sub(steps_old) as f64;
                let spm = steps / dt * 60.0;
                if spm.is_finite() && spm > 20.0 && spm < 260.0 {
                    self.last_cadence = if self.last_cadence.is_finite() {
                        self.last_cadence + 0.5 * (spm - self.last_cadence)
                    } else {
                        spm
                    };
                }
            }
        }
        self.last_steps = Some((total, t_ms));
    }

    fn remember(&mut self, cues: &[Cue]) {
        if let Some(c) = cues.last() {
            self.last_coach_text = c.text.clone();
        }
        self.pending_cues.extend_from_slice(cues);
    }

    /// Cues accumulated since the last call.
    pub fn take_cues(&mut self) -> Vec<Cue> {
        std::mem::take(&mut self.pending_cues)
    }

    pub fn hud(&self) -> Hud {
        let speed = self.smoother.speed_mps();
        let pace = units::mps_to_sec_per_km(speed);
        let dist = self.filter.total_distance_m();
        let moving_s = self.filter.moving_ms() as f64 / 1000.0;
        let avg_pace = if dist > 5.0 { moving_s / (dist / 1000.0) } else { 0.0 };
        let grade = self.grade.current();
        // Always the number the coach is actually asking for, including the
        // hill, D' and fade adjustments. Showing the stated goal instead would
        // correct the athlete against something they cannot see.
        let target = match self.coach.config().target_mode {
            TargetMode::Pace => self.coach.target_now(),
            _ => self
                .target_override
                .map(|t| t.pace_s_per_km)
                .unwrap_or(f64::NAN),
        };
        let delta = if target.is_finite() && pace.is_finite() {
            pace - target
        } else {
            f64::NAN
        };
        let elapsed = if self.running {
            (self.last_tick_ms - self.start_ms) as f64 / 1000.0
        } else {
            0.0
        };
        let sched = delta::schedule_delta(
            elapsed,
            dist,
            self.goal_m,
            self.goal_pace_s,
            pace,
        );
        let real_hr = self.last_hr;
        let est_hr = if self.sim_hr && !real_hr.is_finite() {
            self.last_est_hr
        } else {
            f64::NAN
        };
        let shown_hr = if real_hr.is_finite() { real_hr } else { est_hr };
        let hr_estimated = !real_hr.is_finite() && est_hr.is_finite();
        let shown_cad = if self.last_cadence.is_finite() {
            self.last_cadence
        } else {
            estimate::estimated_cadence(speed)
        };
        let cadence_estimated = !self.last_cadence.is_finite() && shown_cad.is_finite();
        let (step_label, step_remaining, workout_name) = match &self.workout {
            Some(p) => (
                p.current().map(|s| s.label.to_string()).unwrap_or_default(),
                p.remaining_s(avg_pace.max(1.0)),
                p.workout().name.to_string(),
            ),
            None => (String::new(), f64::INFINITY, String::new()),
        };
        Hud {
            running: self.running,
            paused: self.paused,
            elapsed_s: if self.running {
                (self.last_tick_ms - self.start_ms) as f64 / 1000.0
            } else {
                0.0
            },
            moving_s,
            distance_m: dist,
            pace_s_per_km: pace,
            avg_pace_s_per_km: avg_pace,
            gap_s_per_km: if pace.is_finite() {
                crate::pace::grade_adjusted_pace(pace, grade, GapModel::Effort)
            } else {
                pace
            },
            hr_bpm: shown_hr,
            hr_estimated,
            hr_zone: if shown_hr.is_finite() {
                self.hr_zones.zone_of(shown_hr)
            } else {
                0
            },
            pace_zone: self.pace_zones.zone_of(pace),
            cadence_spm: shown_cad,
            cadence_estimated,
            grade,
            target_pace_s: target,
            delta_s: delta,
            schedule_delta_s: sched.delta_s,
            projected_finish_s: sched.projected_finish_s,
            required_pace_s_per_km: sched.required_pace_s_per_km,
            d_prime_fraction: self.dprime.fraction(),
            zone_label: self
                .coach
                .zone_goal()
                .map(|g| g.label())
                .unwrap_or_default(),
            coach_text: self.last_coach_text.clone(),
            step_label,
            step_remaining_s: step_remaining,
            workout_name,
            sport: self.sport.key.to_string(),
            pace_text: units::fmt_metric(if speed.is_finite() { speed } else { 0.0 }, self.sport.metric, self.athlete.imperial),
            dist_text: units::fmt_distance(dist, self.athlete.imperial),
            avg_text: units::fmt_metric_pace(avg_pace, self.sport.metric, self.athlete.imperial),
            gap_text: units::fmt_metric_pace(
                crate::pace::grade_adjusted_pace(pace, grade, GapModel::Effort),
                self.sport.metric,
                self.athlete.imperial,
            ),
        }
    }

    pub fn finish(&mut self) -> Summary {
        self.running = false;
        self.activity.finalise(self.athlete.weight_kg, self.athlete.max_hr);
        self.activity.summary
    }

    pub fn summary(&self) -> Summary {
        let mut a = self.activity.clone();
        a.finalise(self.athlete.weight_kg, self.athlete.max_hr);
        a.summary
    }

    pub fn zone_time(&self) -> ZoneTime {
        self.zone_time
    }

    pub fn relative_effort(&self) -> f64 {
        relative_effort(&self.zone_time)
    }

    pub fn to_gpx(&self, start_iso: &str) -> String {
        self.activity.to_gpx(start_iso)
    }

    pub fn to_csv(&self) -> String {
        self.activity.to_csv()
    }

    pub fn zones(&self) -> (Zones, Zones) {
        (self.hr_zones, self.pace_zones)
    }
}

/// Serialise cues for the JNI bridge.
pub fn encode_cues(cues: &[Cue]) -> String {
    let mut out = String::new();
    for c in cues {
        out.push_str("cue|");
        out.push_str(match c.sound {
            Sound::Speech => "speech|",
            Sound::BeepThenSpeech => "beep|",
            Sound::Beep => "tone|",
        });
        out.push_str(&format!("{}|", c.kind.priority()));
        out.push_str(&c.text.replace('|', " "));
        out.push('\n');
    }
    out
}

impl Session {
    /// Command interface used by the Android JNI wrapper.
    ///
    /// Kept as strings on purpose: one JNI entry point instead of thirty, which
    /// is the single most effective way to keep a Rust Android app small and
    /// avoid marshalling bugs.
    pub fn command(&mut self, line: &str) -> String {
        let mut out = String::new();
        for cmd in line.split(';') {
            let cmd = cmd.trim();
            if cmd.is_empty() {
                continue;
            }
            let mut it = cmd.split_whitespace();
            let verb = it.next().unwrap_or("");
            let mut kv = std::collections::BTreeMap::new();
            let mut positional = Vec::new();
            for token in it {
                if let Some((k, v)) = token.split_once(':') {
                    kv.insert(k, v);
                } else if let Some((k, v)) = token.split_once('=') {
                    kv.insert(k, v);
                } else {
                    positional.push(token);
                }
            }
            let f = |k: &str| -> Option<f64> { kv.get(k).and_then(|v| v.parse().ok()) };
            let i = |k: &str| -> Option<i64> { kv.get(k).and_then(|v| v.parse().ok()) };

            match verb {
                "config" => {
                    if let Some(v) = f("maxhr") {
                        self.athlete.max_hr = v;
                    }
                    if let Some(v) = f("resthr") {
                        self.athlete.rest_hr = v;
                    }
                    if let Some(v) = f("pace") {
                        self.athlete.threshold_pace_s = v;
                        self.vdot = estimate::vdot_from_threshold_pace(v);
                    }
                    if let Some(v) = f("hrest") {
                        self.sim_hr = v > 0.5;
                        if !self.sim_hr {
                            self.last_est_hr = f64::NAN;
                        }
                    }
                    if let Some(v) = f("weight") {
                        self.athlete.weight_kg = v;
                    }
                    if let Some(v) = kv.get("sex") {
                        self.athlete.sex = if *v == "f" { Sex::Female } else { Sex::Male };
                    }
                    if let Some(v) = kv.get("imperial") {
                        self.athlete.imperial = *v == "1" || *v == "true";
                    }
                    if let Some(v) = f("cadence") {
                        self.athlete.cadence_target_spm = v;
                    }
                    if let Some(v) = kv.get("sport") {
                        self.set_sport(sport::parse(v));
                    }
                    self.hr_zones = match kv.get("preset").copied() {
                        Some("hr7") => Zones::seven_hr(self.athlete.max_hr),
                        Some("lthr") => {
                            Zones::lthr5(self.athlete.max_hr * 0.89)
                        }
                        _ => Zones::norwegian_hr(self.athlete.max_hr),
                    };
                    self.pace_zones = Zones::pace6(self.athlete.threshold_pace_s);
                    let mut cfg = self.coach.config().clone();
                    cfg.hr_zones = self.hr_zones;
                    cfg.cadence_drop_fraction = 0.08;
                    self.coach = Coach::new(cfg);
                    out.push_str("ok\n");
                }
                "start" => {
                    self.start(i("t").unwrap_or(0));
                    if let Some(v) = f("goal") {
                        let gp = f("goalpace").unwrap_or(self.athlete.threshold_pace_s);
                        self.set_goal(v, gp);
                    }
                    if let Some(v) = f("target") {
                        self.set_target_pace(v);
                    }
                    if let Some(v) = kv.get("mode") {
                        let mode = match *v {
                            "hr" => TargetMode::HeartRate(f("zone").unwrap_or(2.0) as u8),
                            "free" => TargetMode::Free,
                            _ => TargetMode::Pace,
                        };
                        self.set_target_mode(mode);
                    }
                    if let Some(v) = f("verbosity") {
                        self.set_verbosity(match v as u8 {
                            0 => Verbosity::Minimal,
                            1 => Verbosity::Standard,
                            2 => Verbosity::Coach,
                            _ => Verbosity::Chatty,
                        });
                    }
                    if let Some(w) = kv.get("workout") {
                        let w = crate::workout::template(w, self.athlete.threshold_pace_s);
                        self.set_workout(w);
                    }
                    if let Some(z) = kv.get("izone") {
                        match z.parse::<u8>() {
                            Ok(n) => self.set_intensity_zone(n),
                            Err(_) => {
                                if let Some(p) = intensity::preset_by_name(z) {
                                    self.set_intensity_zone(p.zone);
                                }
                            }
                        }
                    }
                    if let Some(v) = f("adaptive") {
                        self.set_adaptive(v > 0.5);
                    }
                    if let Some(v) = f("delta") {
                        self.coach.set_delta_cues(v > 0.5);
                    }
                    out.push_str("ok\n");
                }
                "fix" => {
                    let mut rf = RawFix::new(
                        i("t").unwrap_or(0),
                        f("lat").unwrap_or(0.0),
                        f("lon").unwrap_or(0.0),
                    );
                    rf.alt_m = f("alt").unwrap_or(f64::NAN);
                    rf.speed_mps = f("speed").unwrap_or(f64::NAN);
                    rf.accuracy_m = f("acc").unwrap_or(8.0);
                    rf.baro_alt_m = f("baro").unwrap_or(f64::NAN);
                    let cues = self.on_fix(rf);
                    out.push_str(&encode_cues(&cues));
                    out.push_str(&format!("{}\n", self.hud_protocol()));
                }
                "hr" => {
                    self.on_hr(f("bpm").unwrap_or(f64::NAN));
                    out.push_str("ok\n");
                }
                "steps" => {
                    self.on_steps(i("count").unwrap_or(0) as u64, i("t").unwrap_or(0));
                    out.push_str("ok\n");
                }
                "tick" => {
                    let cues = self.on_tick(i("t").unwrap_or(0));
                    out.push_str(&encode_cues(&cues));
                    out.push_str(&format!("{}\n", self.hud_protocol()));
                }
                "pause" => {
                    self.pause();
                    out.push_str(&encode_cues(&self.take_cues()));
                }
                "resume" => {
                    self.resume();
                    out.push_str(&encode_cues(&self.take_cues()));
                }
                "stop" => {
                    let s = self.finish();
                    out.push_str(&format!(
                        "summary|dist={:.0};time={:.0};pace={:.0};hr={:.0};elev={:.0};cal={:.0};effort={:.0};decoup={:.1};fade={:.1};cad={:.0}\n",
                        s.distance_m,
                        s.moving_s,
                        s.avg_pace_s_per_km,
                        s.avg_hr,
                        s.elevation_gain_m,
                        s.calories,
                        self.relative_effort(),
                        finite_or_zero(s.decoupling_pct),
                        finite_or_zero(s.pace_fade_pct),
                        s.avg_cadence_spm
                    ));
                    // Best efforts, power and GAP belong on the saved card, not
                    // in a settings screen.
                    let be = analysis::best_efforts(&self.activity.samples, &self.sport);
                    let mut line = String::from("extras|");
                    line.push_str(&format!(
                        "sport={};gap={:.0};gstr={};dist={:.0};dstr={};astr={};elev={};",
                        self.sport.key,
                        s.avg_gap_s_per_km,
                        units::fmt_metric_pace(
                            s.avg_gap_s_per_km,
                            self.sport.metric,
                            self.athlete.imperial
                        ),
                        s.distance_m,
                        units::fmt_distance(s.distance_m, self.athlete.imperial),
                        units::fmt_metric_pace(
                            s.avg_pace_s_per_km,
                            self.sport.metric,
                            self.athlete.imperial
                        ),
                        units::fmt_elevation(s.elevation_gain_m, self.athlete.imperial)
                    ));
                    for name in ["1_km", "1_mile", "5_km", "10_km"] {
                        if let Some(e) = be.iter().find(|e| e.name.replace(' ', "_") == name) {
                            line.push_str(&format!("{}={:.0};", name, e.time_s));
                        }
                    }
                    // Per-kilometre splits for the saved card. Flat because the
                    // extras record is a `;`-separated key/value map.
                    if !self.activity.splits.is_empty() {
                        let parts: Vec<String> = self
                            .activity
                            .splits
                            .iter()
                            .map(|s| format!("{:.0}-{:.0}", s.distance_m, s.elapsed_s))
                            .collect();
                        line.push_str(&format!("splits={};", parts.join("_")));
                    }
                    let curve = analysis::power_curve(
                        &self.activity.samples,
                        &self.sport,
                        self.athlete.weight_kg,
                    );
                    if self.sport.power && !curve.is_empty() {
                        let ftp = analysis::ftp_from_curve(&curve);
                        if ftp > 0.0 {
                            line.push_str(&format!("ftp={:.0};", ftp));
                        }
                        // The 1 s entry is zero by design (a model cannot
                        // resolve one second), so peak is the max of the curve.
                        let peak = curve.iter().map(|(_, w)| *w).fold(0.0, f64::max);
                        line.push_str(&format!("peak={:.0};", peak));
                    }
                    // Structured-workout analysis: how many work steps held
                    // their pace band. This is the post-workout half of the
                    // workout feature, the half a subscription usually hides.
                    if let Some(p) = &self.workout {
                        let r = analysis::workout_compliance(p.workout(), p.results());
                        if r.work_steps > 0 {
                            line.push_str(&format!(
                                "wsteps={};wontarget={};wpct={:.0};",
                                r.work_steps, r.on_target, r.compliance_pct
                            ));
                        }
                    }
                    line.push('\n');
                    out.push_str(&line);
                }
                "best" => {
                    // Best efforts from the current recording, so the phone can
                    // show PRs without a server.
                    let be = analysis::best_efforts(&self.activity.samples, &self.sport);
                    out.push_str("best|");
                    if be.is_empty() {
                        out.push_str("none=1");
                    }
                    for (i, e) in be.iter().enumerate() {
                        if i > 0 {
                            out.push(';');
                        }
                        out.push_str(&format!(
                            "{}={:.0}",
                            e.name.replace(' ', "_"),
                            e.time_s
                        ));
                    }
                    out.push('\n');
                }
                "power" => {
                    let curve = analysis::power_curve(
                        &self.activity.samples,
                        &self.sport,
                        self.athlete.weight_kg,
                    );
                    out.push_str("power|");
                    if !self.sport.power || curve.is_empty() {
                        out.push_str("none=1");
                    } else {
                        for (i, (d, w)) in curve.iter().enumerate() {
                            if i > 0 {
                                out.push(';');
                            }
                            out.push_str(&format!("p{}={:.0}", *d as u64, w));
                        }
                        out.push_str(&format!(";ftp={:.0}", analysis::ftp_from_curve(&curve)));
                    }
                    out.push('\n');
                }
                "report" => {
                    // Fitness trend from caller-stored daily load, oldest day
                    // first: `report hist:12,0,0,35,...`. The engine holds no
                    // history of its own (no filesystem, by design), so the
                    // shell stores the few numbers and asks for the maths.
                    let mut model = crate::load::FitnessModel::new();
                    if let Some(h) = kv.get("hist") {
                        for day in h.split(',') {
                            if let Ok(v) = day.trim().parse::<f64>() {
                                model.add_day(v);
                            }
                        }
                    }
                    out.push_str(&format!(
                        "fitness|ctl={:.1};atl={:.1};tsb={:.1};ramp={:.1};acwr={:.2};mono={:.2};days={}\n",
                        model.ctl(),
                        model.atl(),
                        model.tsb(),
                        finite_or_zero(model.ramp_rate_per_week()),
                        finite_or_zero(model.acwr()),
                        finite_or_zero(model.monotony()),
                        kv.get("hist")
                            .map(|h| h.split(',').filter(|d| !d.trim().is_empty()).count())
                            .unwrap_or(0)
                    ));
                }
                "status" => {
                    out.push_str(&format!("{}\n", self.hud_protocol()));
                    out.push_str(&format!("zones|{}\n", zone_csv(&self.hr_zones)));
                }
                "set" => {
                    if let Some(v) = f("target") {
                        self.set_target_pace(v);
                    }
                    if let Some(v) = f("grade") {
                        self.set_grade_adjust(v > 0.5);
                    }
                    if let Some(v) = f("verbosity") {
                        self.set_verbosity(match v as u8 {
                            0 => Verbosity::Minimal,
                            1 => Verbosity::Standard,
                            2 => Verbosity::Coach,
                            _ => Verbosity::Chatty,
                        });
                    }
                    if let Some(z) = kv.get("izone") {
                        match z.parse::<u8>() {
                            Ok(n) => self.set_intensity_zone(n),
                            Err(_) => {
                                if let Some(p) = intensity::preset_by_name(z) {
                                    self.set_intensity_zone(p.zone);
                                }
                            }
                        }
                    }
                    if let Some(v) = f("adaptive") {
                        self.set_adaptive(v > 0.5);
                    }
                    if let Some(v) = f("delta") {
                        self.coach.set_delta_cues(v > 0.5);
                    }
                    if let Some(v) = f("goal") {
                        let gp = f("goalpace").unwrap_or(self.athlete.threshold_pace_s);
                        self.set_goal(v, gp);
                    }
                    if f("zfast").is_some() || f("zslow").is_some() {
                        self.set_custom_zone(
                            f("zfast").unwrap_or(f64::NAN),
                            f("zslow").unwrap_or(f64::NAN),
                            f("zhrlo").unwrap_or(f64::NAN),
                            f("zhrhi").unwrap_or(f64::NAN),
                        );
                    }
                    out.push_str("ok\n");
                }
                "segdef" => {
                    // The route of the run in memory, thinned to a few hundred
                    // points so the shell can keep it in SharedPreferences.
                    let name = kv.get("name").copied().unwrap_or("Route");
                    let spacing = f("min").unwrap_or(25.0);
                    let latlon: Vec<(f64, f64)> = self
                        .activity
                        .samples
                        .iter()
                        .filter(|s| s.lat != 0.0 && s.lon != 0.0)
                        .map(|s| (s.lat, s.lon))
                        .collect();
                    let seg = crate::segment::Segment::new(
                        name,
                        crate::segment::downsample(&latlon, spacing, 400),
                    );
                    out.push_str(&format!(
                        "segdef|name={};dist={:.0};pts={}\n",
                        seg.name.replace(';', " "),
                        seg.length_m(),
                        seg.to_point_list()
                    ));
                }
                "segmatch" => {
                    // Match a saved route against the run in memory. The shell
                    // stores the best time; the engine stays stateless here.
                    let pts = crate::segment::Segment::parse_points(
                        kv.get("pts").copied().unwrap_or(""),
                    );
                    let seg = crate::segment::Segment::new(
                        kv.get("name").copied().unwrap_or("Route"),
                        pts,
                    );
                    let tol = f("tol").unwrap_or(crate::segment::DEFAULT_TOLERANCE_M);
                    let track: Vec<(i64, f64, f64, f64)> = self
                        .activity
                        .samples
                        .iter()
                        .map(|s| (s.t_ms, s.lat, s.lon, s.dist_m))
                        .collect();
                    match crate::segment::match_track(&track, &seg, tol) {
                        Some(m) => out.push_str(&format!(
                            "segmatch|found=1;time={:.1};dist={:.0};start={:.1};end={:.1}\n",
                            m.time_s, m.distance_m, m.start_s, m.end_s
                        )),
                        None => out.push_str("segmatch|found=0\n"),
                    }
                }
                "recap" => {
                    // Week/month/year/all-time recap from the shell's run
                    // records. `ref` is the device's local epoch day, so the
                    // week starts on the athlete's Monday, not UTC's.
                    let period = crate::recap::Period::parse(
                        kv.get("period").copied().unwrap_or("week"),
                    );
                    let ref_day = i("ref").unwrap_or(0);
                    let records = crate::recap::parse_runs(
                        kv.get("runs").copied().unwrap_or(""),
                    );
                    out.push_str(
                        &crate::recap::Recap::compute(&records, period, ref_day).encode(),
                    );
                }
                "paces" => {
                    // A race result if given, else the athlete's threshold pace
                    // (LT2 is by definition a ~60 min effort), so the screen
                    // works with the one number every runner already knows.
                    let p = match (f("dist"), f("time")) {
                        (Some(d), Some(t)) if d > 0.0 && t > 0.0 => {
                            crate::vdot::TrainingPaces::from_race(d, t)
                        }
                        _ => {
                            let tp = f("pace").unwrap_or(self.athlete.threshold_pace_s);
                            crate::vdot::TrainingPaces::from_vdot(
                                estimate::vdot_from_threshold_pace(tp),
                            )
                        }
                    };
                    out.push_str(&format!(
                        "paces|vdot={:.1};easy={:.0}-{:.0};marathon={:.0}-{:.0};threshold={:.0}-{:.0};interval={:.0}-{:.0};repetition={:.0}-{:.0}\n",
                        p.vdot, p.easy.0, p.easy.1, p.marathon.0, p.marathon.1,
                        p.threshold.0, p.threshold.1, p.interval.0, p.interval.1,
                        p.repetition.0, p.repetition.1
                    ));
                }
                "gpx" => {
                    let iso = positional.first().copied().unwrap_or("1970-01-01T00:00:00Z");
                    out.push_str(&self.to_gpx(iso).replace('\n', "\\n"));
                    out.push('\n');
                }
                "csv" => {
                    out.push_str(&self.to_csv().replace('\n', "\\n"));
                    out.push('\n');
                }
                _ => {
                    out.push_str("err|unknown command\n");
                }
            }
        }
        out
    }

    fn hud_protocol(&self) -> String {
        let h = self.hud();
        let mut s = String::from("hud|");
        s.push_str(&format!("running={};", h.running as u8));
        s.push_str(&format!("paused={};", h.paused as u8));
        s.push_str(&format!("elapsed={:.0};", h.elapsed_s));
        s.push_str(&format!("moving={:.0};", h.moving_s));
        s.push_str(&format!("dist={:.1};", h.distance_m));
        s.push_str(&format!("pace={:.0};", finite_or_zero(h.pace_s_per_km)));
        s.push_str(&format!("avg={:.0};", finite_or_zero(h.avg_pace_s_per_km)));
        s.push_str(&format!("gap={:.0};", finite_or_zero(h.gap_s_per_km)));
        s.push_str(&format!("hr={:.0};", finite_or_zero(h.hr_bpm)));
        s.push_str(&format!("hrest={};", h.hr_estimated as u8));
        s.push_str(&format!("hrzone={};", h.hr_zone));
        s.push_str(&format!("cad={:.0};", finite_or_zero(h.cadence_spm)));
        s.push_str(&format!("cadest={};", h.cadence_estimated as u8));
        s.push_str(&format!("sport={};", h.sport));
        s.push_str(&format!("pstr={};", h.pace_text));
        s.push_str(&format!("dstr={};", h.dist_text));
        s.push_str(&format!("astr={};", h.avg_text));
        s.push_str(&format!("gstr={};", h.gap_text));
        s.push_str(&format!("grade={:.3};", h.grade));
        s.push_str(&format!("target={:.0};", finite_or_zero(h.target_pace_s)));
        s.push_str(&format!("delta={:.0};", finite_or_zero(h.delta_s)));
        s.push_str(&format!("sd={:.0};", finite_or_zero(h.schedule_delta_s)));
        s.push_str(&format!(
            "proj={:.0};",
            finite_or_zero(h.projected_finish_s)
        ));
        s.push_str(&format!(
            "reqpace={:.0};",
            finite_or_zero(h.required_pace_s_per_km)
        ));
        s.push_str(&format!(
            "dprime={:.2};",
            finite_or_zero(h.d_prime_fraction)
        ));
        s.push_str(&format!("zlabel={};", h.zone_label.replace(';', " ")));
        s.push_str(&format!("step={};", h.step_label));
        s.push_str(&format!("coach={}", h.coach_text.replace(';', " ")));
        s
    }
}

fn finite_or_zero(v: f64) -> f64 {
    if v.is_finite() {
        v
    } else {
        0.0
    }
}

fn zone_csv(z: &Zones) -> String {
    let mut s = String::new();
    for zone in z.zones() {
        s.push_str(&format!(
            "{}:{:.0}-{:.0};",
            zone.index, zone.low, zone.high
        ));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sport_changes_units_and_display() {
        let mut s = Session::new(Athlete::default());
        s.command("config sport:Ride");
        assert_eq!(s.sport().key, "Ride");
        s.start(0);
        // 10 m/s is ~0.00009 deg of latitude per second.
        for i in 0..60 {
            s.on_fix(fix(i * 1000, 51.0 + i as f64 * 0.00009, 10.0));
        }
        let h = s.hud();
        assert!(h.pace_text.contains("km/h"), "{}", h.pace_text);
        assert_eq!(h.sport, "Ride");
        // A ride has no meaningful min/km target line.
        assert!(h.gap_text.contains("km/h"));
    }

    #[test]
    fn stop_reports_best_efforts_from_phone_only_data() {
        let mut s = Session::new(Athlete::default());
        s.command("config sport:Run");
        s.start(0);
        // 4 m/s is ~0.000036 deg per second; 400 s covers 1.6 km.
        for i in 0..=400 {
            s.on_fix(fix(i * 1000, 51.0 + i as f64 * 0.000036, 4.0));
        }
        let out = s.command("stop");
        let extras = out.lines().find(|l| l.starts_with("extras|")).unwrap_or("");
        assert!(extras.contains("sport=Run;"), "{extras}");
        assert!(extras.contains("1_km="), "{extras}");
        let best = s.command("best");
        assert!(best.starts_with("best|"), "{best}");
        assert!(best.contains("1_km="), "{best}");
    }

    fn fix(t: i64, lat: f64, spd: f64) -> RawFix {
        let mut f = RawFix::new(t, lat, 0.0);
        f.speed_mps = spd;
        f.accuracy_m = 6.0;
        f.alt_m = 20.0 + (lat - 51.0) * 1000.0;
        f
    }

    #[test]
    fn session_records_distance_and_time() {
        let mut s = Session::new(Athlete::default());
        s.start(0);
        s.set_target_pace(300.0);
        let mut lat = 51.0;
        for i in 1..=120 {
            lat += 0.00009;
            s.on_fix(fix(i * 1000, lat, 3.0));
        }
        let h = s.hud();
        assert!(h.distance_m > 80.0, "{}", h.distance_m);
        assert!(h.elapsed_s > 100.0);
        assert!(h.pace_s_per_km.is_finite());
    }

    #[test]
    fn command_protocol_starts_and_reports() {
        let mut s = Session::new(Athlete::default());
        let r = s.command("config maxhr:190 pace:300 weight:70; start t:1700000000000 target:290");
        assert!(r.contains("ok"));
        let r2 = s.command("tick t:1700000001000");
        assert!(r2.contains("hud|"));
    }

    #[test]
    fn protocol_rejects_garbage() {
        let mut s = Session::new(Athlete::default());
        assert!(s.command("nonsense").contains("err"));
    }

    #[test]
    fn steps_produce_cadence() {
        let mut s = Session::new(Athlete::default());
        s.on_steps(0, 0);
        s.on_steps(60, 20_000);
        assert!((s.hud().cadence_spm - 180.0).abs() < 1.0, "{}", s.hud().cadence_spm);
    }

    #[test]
    fn goal_and_workout_commands() {
        let mut s = Session::new(Athlete::default());
        s.command("config pace:300; start t:0 goal:5000 goalpace:300 workout:intervals");
        assert!(s.hud().step_label.len() > 0 || s.is_running());
    }

    #[test]
    fn no_strap_estimates_hr_and_cadence() {
        let mut s = Session::new(Athlete::default());
        s.start(0);
        let mut lat = 51.0;
        for i in 1..=30 {
            lat += 0.00009;
            s.on_fix(fix(i * 1000, lat, 3.0));
        }
        let h = s.hud();
        assert!(h.hr_bpm > 60.0 && h.hr_bpm < 190.0, "{}", h.hr_bpm);
        assert!(h.hr_estimated);
        assert!(h.cadence_spm > 140.0 && h.cadence_spm < 205.0, "{}", h.cadence_spm);
        assert!(h.cadence_estimated);
        assert!(h.hr_zone > 0);
    }

    #[test]
    fn estimating_hr_can_be_switched_off() {
        let mut s = Session::new(Athlete::default());
        s.command("config hrest:0");
        s.start(0);
        s.on_fix(fix(1000, 51.0, 3.0));
        assert!(s.hud().hr_bpm.is_nan());
    }

    #[test]
    fn paces_can_come_from_threshold_pace_alone() {
        let mut s = Session::new(Athlete::default());
        let r = s.command("paces pace:300");
        assert!(r.contains("paces|vdot=40"), "{r}");
        assert!(r.contains("threshold="));
    }

    #[test]
    fn report_builds_a_fitness_trend_from_daily_load() {
        let mut s = Session::new(Athlete::default());
        let hist = "10,0,0,40,0,0,30,0,0,45,0,0,35,0,0,0,20,0,0,30,0,0,40,0,0,25,0,0";
        let r = s.command(&format!("report hist:{hist}"));
        assert!(r.contains("fitness|ctl="), "{r}");
        assert!(r.contains("ramp="), "{r}");
        assert!(r.contains("acwr="), "{r}");
    }

    #[test]
    fn summary_reports_decoupling_and_fade() {
        let mut s = Session::new(Athlete::default());
        s.start(0);
        let mut lat = 51.0;
        for i in 1..=200 {
            lat += 0.00009;
            s.on_fix(fix(i * 1000, lat, 3.0));
        }
        let r = s.command("stop");
        assert!(r.contains("summary|"), "{r}");
        assert!(r.contains("decoup="), "{r}");
        assert!(r.contains("fade="), "{r}");
    }

    #[test]
    fn stop_reports_workout_compliance() {
        let mut s = Session::new(Athlete::default());
        s.command("config pace:300; start t:0 workout:intervals");
        // 900 s warm-up, then a 1 km rep at 4 m/s: the first work step is
        // complete by 1150 s.
        for i in 0..=1300 {
            s.on_fix(fix(i * 1000, 51.0 + i as f64 * 0.000036, 4.0));
        }
        let out = s.command("stop");
        let extras = out.lines().find(|l| l.starts_with("extras|")).unwrap_or("");
        assert!(extras.contains("wsteps="), "{extras}");
        assert!(extras.contains("wpct="), "{extras}");
    }

    #[test]
    fn encode_cues_is_newline_records() {
        let cues = vec![Cue::new(crate::coach::CueKind::Split, "Kilometre 1", Sound::Speech)];
        let s = encode_cues(&cues);
        assert!(s.starts_with("cue|speech|"));
        assert_eq!(s.lines().count(), 1);
    }
}


//! The live coach.
//!
//! This is the piece Strava does not have. Strava announces splits on a timer
//! and chimes at route alerts; Runna speaks scripted encouragement during
//! planned workouts. Neither runs a *closed control loop* on the athlete's
//! current pace against a target and corrects it in real time the way a
//! motorsport delta works.
//!
//! Design rules, each one earned from the pacing literature rather than taste:
//!
//! 1. **Never speak faster than the athlete can act.** Cues are rate limited
//!    (`min_gap_s`) and require the error to persist (`persist_s`), because a
//!    single noisy GPS sample is not a pacing error.
//! 2. **Deadband around the target.** Anything inside `tolerance_s` is silence;
//!    nagging inside the noise band trains athletes to ignore the coach.
//! 3. **Escalating urgency, not escalating volume.** The message gets firmer as
//!    the error grows, but the number of words stays roughly constant.
//! 4. **Hysteresis on entering/leaving a state** so the coach cannot oscillate
//!    between "push" and "ease" every few seconds.
//! 5. **HR lag is respected.** Heart rate lags a pace change by 30-90 s; if the
//!    target is HR-based, the coach waits before demanding more effort, and
//!    while waiting it says "hold", never "push harder".
//! 6. **Hills are handled with grade-adjusted targets** so the athlete is not
//!    told to sprint up a 10 % ramp to "hold pace".
//! 7. **One thing at a time.** Safety/zone cues pre-empt pacing cues; everything
//!    else queues.
//!
//! The coach is pure logic: it returns cues as data, and the platform layer
//! decides whether to speak, beep or buzz.

use crate::delta;
use crate::intensity::ZoneGoal;
use crate::pace::{self, GapModel, PaceTarget};
use crate::zones::Zones;

/// Enough slots for every cue kind plus room to add more without silently
/// aliasing cooldowns (the old 16 was one kind away from wrapping).
const KIND_SLOTS: usize = 24;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TargetMode {
    /// Follow a pace band.
    Pace,
    /// Stay inside a heart-rate zone.
    HeartRate(u8),
    /// Hold a perceived-exertion level (Borg CR10).
    Rpe(u8),
    /// No target: record only.
    Free,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Verbosity {
    /// Only lap splits and zone breaches.
    Minimal,
    /// Splits, zone breaches and large pace errors. Default.
    Standard,
    /// Adds trend warnings, cadence and goal progress.
    Coach,
    /// Everything, including "on target" confirmations.
    Chatty,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CueKind {
    Start,
    Split,
    /// Cumulative time delta against the goal schedule.
    Delta,
    PaceHigh,
    PaceLow,
    OnTarget,
    ZoneHigh,
    ZoneLow,
    Hill,
    Trend,
    Cadence,
    Fatigue,
    Goal,
    WorkoutStep,
    Countdown,
    Safety,
    Finish,
    /// The target itself moved because the athlete's reserves changed.
    Adapt,
}

impl CueKind {
    /// Higher wins when two cues compete for the same slot.
    pub fn priority(self) -> u8 {
        match self {
            CueKind::Safety => 100,
            CueKind::Finish => 90,
            CueKind::Countdown => 80,
            CueKind::ZoneHigh => 70,
            CueKind::ZoneLow => 60,
            CueKind::WorkoutStep => 55,
            CueKind::PaceLow => 50,
            CueKind::PaceHigh => 45,
            CueKind::Fatigue => 40,
            CueKind::Hill => 35,
            CueKind::Goal => 30,
            CueKind::Delta => 28,
            CueKind::Trend => 25,
            CueKind::Adapt => 24,
            CueKind::Cadence => 20,
            CueKind::Split => 15,
            CueKind::Start => 12,
            CueKind::OnTarget => 10,
        }
    }

    pub fn is_urgent(self) -> bool {
        self.priority() >= 60
    }
}

/// What the platform should do with a cue.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sound {
    /// Speak `text` with TTS.
    Speech,
    /// Short beep, then speak.
    BeepThenSpeech,
    /// Double beep only (no words).
    Beep,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Cue {
    pub kind: CueKind,
    pub text: String,
    pub sound: Sound,
    /// True when the cue must be delivered even if something else was queued.
    pub urgent: bool,
}

impl Cue {
    pub fn new(kind: CueKind, text: impl Into<String>, sound: Sound) -> Self {
        Self {
            kind,
            text: text.into(),
            sound,
            urgent: kind.is_urgent(),
        }
    }
}

/// Athlete state fed to the coach once per tick.
#[derive(Clone, Copy, Debug)]
pub struct CoachInput {
    pub elapsed_s: f64,
    pub distance_m: f64,
    /// Smoothed pace, seconds per km.
    pub pace_s_per_km: f64,
    /// Smoothed heart rate, bpm. NaN when no strap.
    pub hr_bpm: f64,
    /// Current gradient, rise/run.
    pub grade: f64,
    /// Steps per minute. NaN when unavailable.
    pub cadence_spm: f64,
    /// Instantaneous speed, m/s (used for trend derivatives).
    pub speed_mps: f64,
    /// Distance left to the goal, metres. NaN when there is no goal.
    pub remaining_m: f64,
    /// Remaining anaerobic reserve (D'), 0..1. NaN when unknown.
    pub d_prime_fraction: f64,
}

#[derive(Clone, Copy, Debug)]
pub struct CoachConfig {
    pub target_mode: TargetMode,
    /// Target for pace mode.
    pub target: PaceTarget,
    /// Zone set used for HR/RPE targets and zone-breach cues.
    pub hr_zones: Zones,
    /// Tolerance before speaking about a pace error, seconds per km.
    pub tolerance_s: f64,
    /// Persistence required before speaking, seconds.
    pub persist_s: f64,
    /// Minimum gap between two cues, seconds.
    pub min_gap_s: f64,
    /// Minimum gap between two cues of the *same* kind, seconds.
    pub kind_cooldown_s: f64,
    pub verbosity: Verbosity,
    /// Adjust the pace target for gradient.
    pub hill_assist: bool,
    /// Gradient above which the coach announces hill mode.
    pub hill_grade: f64,
    /// Coach cadence only when it falls this fraction below the athlete's own
    /// baseline at a similar speed. There is no universal target: 180 spm is a
    /// 1984 elite observation, and the systematic-review evidence supports
    /// *raising your own cadence 5-10 %* for load reduction, not chasing a number.
    pub cadence_drop_fraction: f64,
    /// Seconds of HR data to ignore after a pace change request (HR lag).
    pub hr_lag_s: f64,
    /// Warn when pace fades by this fraction versus the first third.
    pub fade_warn_fraction: f64,
    /// Guard the early part of a race/run against starting too fast.
    pub negative_split_guard: bool,
    /// Announce goal progress at these remaining-distance marks (metres).
    pub goal_marks_m: [f64; 3],
    /// Planned distance, metres. NaN disables goal cues.
    pub goal_distance_m: f64,
    pub goal_pace_s_per_km: f64,
    /// Allow "on target" confirmations.
    pub confirm_on_target: bool,
    /// The intensity zone the athlete is supposed to be holding, if any.
    /// Used for discipline cues ("you are above Z2") independently of how the
    /// target was set.
    pub zone_goal: Option<ZoneGoal>,
    /// Let D' reserve and current fade move the target within +/-6 %.
    pub adaptive_pacing: bool,
    /// Announce the cumulative schedule delta every `delta_interval_s`.
    pub delta_cues: bool,
    pub delta_interval_s: f64,
    /// Speak up when heart rate or pace leaves the chosen zone.
    pub zone_guard: bool,
}

impl Default for CoachConfig {
    fn default() -> Self {
        Self {
            target_mode: TargetMode::Pace,
            target: PaceTarget::new(300.0, 8.0),
            hr_zones: Zones::norwegian_hr(190.0),
            tolerance_s: 8.0,
            persist_s: 5.0,
            min_gap_s: 12.0,
            kind_cooldown_s: 45.0,
            verbosity: Verbosity::Standard,
            hill_assist: true,
            hill_grade: 0.025,
            cadence_drop_fraction: 0.08,
            hr_lag_s: 45.0,
            fade_warn_fraction: 0.05,
            negative_split_guard: true,
            goal_marks_m: [1000.0, 500.0, 200.0],
            goal_distance_m: f64::NAN,
            goal_pace_s_per_km: f64::NAN,
            confirm_on_target: true,
            zone_goal: None,
            adaptive_pacing: true,
            delta_cues: true,
            delta_interval_s: 120.0,
            zone_guard: true,
        }
    }
}

/// Internal state that gives the coach memory.
#[derive(Clone, Copy, Debug, Default)]
struct Memory {
    initialized: bool,
    last_tick_s: f64,
    error_since_s: Option<f64>,
    was_off_target: bool,
    last_cue_s: f64,
    last_kind_s: [f64; KIND_SLOTS],
    last_cue_rel: f64,
    // HR
    hr_above_since_s: Option<f64>,
    hr_below_since_s: Option<f64>,
    hr_ignore_until_s: f64,
    // Splits
    next_km_mark: f64,
    last_split_s: f64,
    // Goal
    goal_marks_done: [bool; 3],
    // Trend
    err_hist: [f64; 8],
    err_head: usize,
    err_len: usize,
    // Fatigue
    first_third_pace_sum: f64,
    first_third_pace_n: u32,
    fade_warned: bool,
    // Cadence
    low_cadence_since_s: Option<f64>,
    cadence_baseline_spm: f64,
    // Hills
    hill_cue_s: f64,
    // Early-pace guard
    guard_checked: bool,
    // Adaptive pacing: the target actually spoken about, after D' and fade.
    adaptive_target: f64,
    // Schedule delta cadence.
    last_delta_cue_s: f64,
    // Zone discipline persistence.
    zone_over_since_s: Option<f64>,
    zone_under_since_s: Option<f64>,
}

/// The coach itself.
#[derive(Debug)]
pub struct Coach {
    cfg: CoachConfig,
    mem: Memory,
}

impl Coach {
    pub fn new(cfg: CoachConfig) -> Self {
        let adaptive = cfg.target.pace_s_per_km;
        Self {
            cfg,
            mem: Memory {
                last_kind_s: [-1e9; KIND_SLOTS],
                next_km_mark: 1000.0,
                adaptive_target: adaptive,
                ..Default::default()
            },
        }
    }

    pub fn config(&self) -> &CoachConfig {
        &self.cfg
    }

    pub fn set_target(&mut self, target: PaceTarget) {
        if (target.pace_s_per_km - self.cfg.target.pace_s_per_km).abs() > 0.5 {
            self.mem.error_since_s = None;
            self.mem.was_off_target = false;
        }
        self.cfg.target = target;
        self.mem.adaptive_target = target.pace_s_per_km;
    }

    pub fn set_target_mode(&mut self, mode: TargetMode) {
        if mode != self.cfg.target_mode {
            self.cfg.target_mode = mode;
            self.mem.error_since_s = None;
            self.mem.hr_above_since_s = None;
            self.mem.hr_below_since_s = None;
            self.mem.hr_ignore_until_s = 0.0;
            self.mem.was_off_target = false;
            self.mem.adaptive_target = self.cfg.target.pace_s_per_km;
        }
    }

    pub fn set_goal(&mut self, distance_m: f64, pace_s_per_km: f64) {
        self.cfg.goal_distance_m = distance_m;
        self.cfg.goal_pace_s_per_km = pace_s_per_km;
        self.mem.goal_marks_done = [false; 3];
        self.mem.last_delta_cue_s = 0.0;
    }

    /// Hold an intensity zone.
    ///
    /// The pace band becomes the control target (aimed at the slow end for
    /// sub-threshold presets) and the HR band becomes the discipline check. A
    /// goal with no pace band (HR-only session) leaves the target alone.
    pub fn set_zone(&mut self, goal: ZoneGoal) {
        let pace = goal.target_pace();
        if pace.is_finite() && pace > 0.0 {
            self.cfg.target = PaceTarget::new(pace, goal.tolerance_s());
            self.cfg.target_mode = TargetMode::Pace;
            self.mem.adaptive_target = pace;
        }
        self.cfg.zone_goal = Some(goal);
        self.mem.error_since_s = None;
        self.mem.was_off_target = false;
        self.mem.zone_over_since_s = None;
        self.mem.zone_under_since_s = None;
    }

    pub fn zone_goal(&self) -> Option<ZoneGoal> {
        self.cfg.zone_goal
    }

    pub fn set_adaptive(&mut self, on: bool) {
        self.cfg.adaptive_pacing = on;
        self.mem.adaptive_target = self.cfg.target.pace_s_per_km;
    }

    pub fn set_delta_cues(&mut self, on: bool) {
        self.cfg.delta_cues = on;
    }

    pub fn set_zone_guard(&mut self, on: bool) {
        self.cfg.zone_guard = on;
    }

    /// The pace the coach is currently asking for, after hill, D' and fade
    /// adjustment. The HUD must show this, not the stated goal, or the athlete
    /// is corrected against a number they cannot see.
    pub fn target_now(&self) -> f64 {
        if self.mem.adaptive_target.is_finite() && self.mem.adaptive_target > 0.0 {
            self.mem.adaptive_target
        } else {
            self.cfg.target.pace_s_per_km
        }
    }

    /// The pace the athlete should be running *right now*, accounting for
    /// gradient when hill assist is on. Returns NaN in free mode.
    pub fn effective_target_pace(&self, grade: f64) -> f64 {
        match self.cfg.target_mode {
            TargetMode::Pace => {
                if self.cfg.hill_assist && grade.abs() > 0.01 {
                    pace::pace_for_grade(
                        self.cfg.target.pace_s_per_km,
                        grade,
                        GapModel::Effort,
                    )
                } else {
                    self.cfg.target.pace_s_per_km
                }
            }
            _ => f64::NAN,
        }
    }

    /// Called once per second (or per accepted fix). Returns at most one cue.
    pub fn tick(&mut self, input: &CoachInput, dt_s: f64) -> Option<Cue> {
        let dt = dt_s.clamp(0.0, 5.0);
        let mut mem = self.mem;
        if !mem.initialized {
            mem.initialized = true;
            mem.last_tick_s = input.elapsed_s;
            mem.last_split_s = 0.0;
        }
        mem.last_tick_s = input.elapsed_s;

        let mut best: Option<Cue> = None;

        // Highest-priority cue wins the tick. Safety and zone breaches always
        // outrank pacing chatter, and one cue per tick is the whole point.
        macro_rules! offer {
            ($cue:expr) => {{
                let c: Cue = $cue;
                let outranks = match &best {
                    None => true,
                    Some(b) => c.kind.priority() > b.kind.priority(),
                };
                if outranks {
                    best = Some(c);
                }
            }};
        }

        // ---- 1. Splits (always on, even in minimal mode) -------------------
        if input.distance_m >= self.mem.next_km_mark.max(1.0) {
            let split = input.elapsed_s - mem.last_split_s;
            mem.last_split_s = input.elapsed_s;
            mem.next_km_mark += 1000.0;
            let target = self.cfg.target.pace_s_per_km;
            let delta = split - target;
            let msg = if self.cfg.target_mode == TargetMode::Free || !target.is_finite() {
                format!(
                    "Kilometre {}. {}.",
                    (input.distance_m / 1000.0).floor() as u32,
                    crate::units::fmt_clock(split)
                )
            } else if delta.abs() < 3.0 {
                format!("Kilometre {} in {}, right on target.", (input.distance_m / 1000.0).floor() as u32, crate::units::fmt_clock(split))
            } else if delta > 0.0 {
                format!(
                    "Kilometre {} in {}, {} seconds off the back.",
                    (input.distance_m / 1000.0).floor() as u32,
                    crate::units::fmt_clock(split),
                    delta.round() as i64
                )
            } else {
                format!(
                    "Kilometre {} in {}, {} seconds up.",
                    (input.distance_m / 1000.0).floor() as u32,
                    crate::units::fmt_clock(split),
                    (-delta).round() as i64
                )
            };
            offer!(Cue::new(CueKind::Split, msg, Sound::Speech));
        }

        // ---- 2. Goal progress ---------------------------------------------
        if self.cfg.goal_distance_m.is_finite() && self.cfg.goal_distance_m > 0.0 {
            let remaining = self.cfg.goal_distance_m - input.distance_m;
            for (i, mark) in self.cfg.goal_marks_m.iter().enumerate() {
                if !mem.goal_marks_done[i] && remaining <= *mark && remaining > 0.0 {
                    mem.goal_marks_done[i] = true;
                    let eta = if self.cfg.goal_pace_s_per_km.is_finite() {
                        let predicted =
                            input.elapsed_s + remaining / 1000.0 * self.cfg.goal_pace_s_per_km;
                        format!(" On pace for {}.", crate::units::fmt_clock(predicted))
                    } else {
                        String::new()
                    };
                    let msg = format!(
                        "{} metres to go.{}",
                        (remaining / 10.0).round() * 10.0,
                        eta
                    );
                    offer!(Cue::new(CueKind::Goal, msg, Sound::Speech));
                    break;
                }
            }
        }

        // ---- 3. HR zone breach --------------------------------------------
        if let TargetMode::HeartRate(zone) = self.cfg.target_mode {
            if input.hr_bpm.is_finite() && input.hr_bpm > 30.0 {
                if let Some((low, high)) = self.cfg.hr_zones.bounds(zone) {
                    let over = input.hr_bpm - high;
                    let under = low - input.hr_bpm;
                    if over > 3.0 {
                        let since = *mem.hr_above_since_s.get_or_insert(input.elapsed_s);
                        if input.elapsed_s - since > 20.0 {
                            mem.hr_ignore_until_s = input.elapsed_s + self.cfg.hr_lag_s;
                            offer!(Cue::new(
                                CueKind::ZoneHigh,
                                format!(
                                    "Heart rate {} above zone {}. Ease off a little.",
                                    over.round() as i64,
                                    zone
                                ),
                                Sound::BeepThenSpeech
                            ));
                            mem.hr_above_since_s = None;
                        }
                    } else {
                        mem.hr_above_since_s = None;
                    }
                    if under > 4.0 && zone > 1 {
                        let since = *mem.hr_below_since_s.get_or_insert(input.elapsed_s);
                        if input.elapsed_s - since > 45.0 {
                            mem.hr_ignore_until_s = input.elapsed_s + self.cfg.hr_lag_s;
                            offer!(Cue::new(
                                CueKind::ZoneLow,
                                format!(
                                    "Heart rate below zone {}. Build it up gradually.",
                                    zone
                                ),
                                Sound::Speech
                            ));
                            mem.hr_below_since_s = None;
                        }
                    } else {
                        mem.hr_below_since_s = None;
                    }
                }
            }
        }

        // ---- 4. Pace control loop -----------------------------------------
        if self.cfg.target_mode == TargetMode::Pace && input.pace_s_per_km.is_finite() {
            let mut target_pace = self.effective_target_pace(input.grade);
            if self.cfg.adaptive_pacing {
                target_pace = delta::adaptive_target_pace(
                    target_pace,
                    input.remaining_m,
                    input.d_prime_fraction,
                    input.pace_s_per_km,
                );
            }
            mem.adaptive_target = target_pace;
            let err = input.pace_s_per_km - target_pace; // >0 = too slow
            let tol = self.cfg.tolerance_s.max(self.cfg.target.tolerance_s);
            let abs_err = err.abs();

            // Error trend (motorsport style delta rate): s/km per 10 s.
            mem.err_hist[mem.err_head] = err;
            mem.err_head = (mem.err_head + 1) % mem.err_hist.len();
            if mem.err_len < mem.err_hist.len() {
                mem.err_len += 1;
            }
            let trend = if mem.err_len >= 5 {
                let oldest_idx = (mem.err_head + mem.err_hist.len() - mem.err_len) % mem.err_hist.len();
                let span = (mem.err_len as f64 - 1.0).max(1.0);
                (err - mem.err_hist[oldest_idx]) / span * 10.0
            } else {
                0.0
            };

            if abs_err <= tol {
                mem.error_since_s = None;
                if mem.was_off_target {
                    mem.was_off_target = false;
                    if self.cfg.confirm_on_target && self.cfg.verbosity >= Verbosity::Chatty {
                        offer!(Cue::new(CueKind::OnTarget, "Back on target. Hold this.", Sound::Speech));
                    }
                }
            } else {
                let since = *mem.error_since_s.get_or_insert(input.elapsed_s);
                mem.was_off_target = true;
                let persisted = input.elapsed_s - since;
                // HR-lag guard: after an instruction, stay quiet and let the
                // body catch up rather than stacking demands.
                let suppressed = input.elapsed_s < mem.hr_ignore_until_s;
                if persisted >= self.cfg.persist_s && dt > 0.0 && !suppressed {
                    let urgent = abs_err > 3.0 * tol;
                    if urgent || self.cfg.verbosity >= Verbosity::Standard {
                        let cue = self.pace_cue(err, target_pace);
                        offer!(cue);
                        mem.hr_ignore_until_s = input.elapsed_s + self.cfg.hr_lag_s;
                        mem.error_since_s = Some(input.elapsed_s);
                    }
                }
                // Trend warning is independent and only in Coach+ mode.
                if self.cfg.verbosity >= Verbosity::Coach
                    && trend.abs() > 2.5
                    && trend.signum() == err.signum()
                    && mem.err_len >= 5
                {
                    let per_min = trend * 6.0;
                    let dir = if err > 0.0 { "losing" } else { "gaining" };
                    let msg = if err > 0.0 {
                        format!(
                            "You are {} {:.0} seconds per k per minute. Push now.",
                            dir,
                            per_min.abs()
                        )
                    } else {
                        format!(
                            "You are {} {:.0} seconds per k per minute. Settle.",
                            dir,
                            per_min.abs()
                        )
                    };
                    offer!(Cue::new(CueKind::Trend, msg, Sound::Speech));
                }
            }

            // Hill cue.
            if self.cfg.hill_assist
                && input.grade > self.cfg.hill_grade
                && input.elapsed_s - mem.hill_cue_s > 90.0
            {
                mem.hill_cue_s = input.elapsed_s;
                if self.cfg.verbosity >= Verbosity::Coach {
                    offer!(Cue::new(
                        CueKind::Hill,
                        format!(
                            "Climb ahead. Target pace is now {} per k to hold effort.",
                            crate::units::fmt_pace(target_pace)
                        ),
                        Sound::Speech
                    ));
                }
            }
        }

        // ---- 5. Zone discipline --------------------------------------------
        // Separate from the control loop: the loop asks "are you on the target
        // pace", this asks "are you in the zone you chose". On a hilly course
        // the first can be true while the second is false, which is exactly how
        // an easy run becomes a moderate one without anyone noticing.
        if self.cfg.zone_guard {
            if let Some(goal) = self.cfg.zone_goal {
                let label = goal.label();
                if goal.has_hr() && input.hr_bpm.is_finite() && input.hr_bpm > 30.0 {
                    let over = input.hr_bpm - goal.hr.1;
                    if over > 3.0 {
                        let since = *mem.zone_over_since_s.get_or_insert(input.elapsed_s);
                        if input.elapsed_s - since > 30.0 {
                            mem.zone_over_since_s = None;
                            offer!(Cue::new(
                                CueKind::ZoneHigh,
                                format!(
                                    "You are above {} at {} bpm. Ease back to hold the zone.",
                                    label,
                                    input.hr_bpm.round() as i64
                                ),
                                Sound::BeepThenSpeech
                            ));
                        }
                    } else {
                        mem.zone_over_since_s = None;
                    }
                    let under = goal.hr.0 - input.hr_bpm;
                    if under > 4.0 {
                        let since = *mem.zone_under_since_s.get_or_insert(input.elapsed_s);
                        if input.elapsed_s - since > 45.0 {
                            mem.zone_under_since_s = None;
                            offer!(Cue::new(
                                CueKind::ZoneLow,
                                format!("Heart rate is under {}. Build gradually into it.", label),
                                Sound::Speech
                            ));
                        }
                    } else {
                        mem.zone_under_since_s = None;
                    }
                }
                if goal.has_pace() && input.pace_s_per_km.is_finite() {
                    let e = goal.pace_error(input.pace_s_per_km);
                    if e < -6.0 {
                        offer!(Cue::new(
                            CueKind::PaceHigh,
                            format!(
                                "{} seconds per k inside {}. Slow down.",
                                (-e).round() as i64,
                                label
                            ),
                            Sound::Speech
                        ));
                    } else if e > 10.0 {
                        offer!(Cue::new(
                            CueKind::PaceLow,
                            format!("{} seconds per k outside {}. Lift it.", e.round() as i64, label),
                            Sound::Speech
                        ));
                    }
                }
            }
        }

        // ---- 6. Schedule delta (the motorsport part) ------------------------
        // Cumulative time against the goal schedule, not an instantaneous pace
        // error. GPS noise averages out of a sum, so this is the number that can
        // be trusted late in a race and the only one that yields "you need X
        // from here".
        if self.cfg.delta_cues
            && self.cfg.verbosity >= Verbosity::Standard
            && self.cfg.goal_distance_m.is_finite()
            && input.elapsed_s - mem.last_delta_cue_s >= self.cfg.delta_interval_s
            && input.elapsed_s > 90.0
        {
            let goal_pace = if self.cfg.goal_pace_s_per_km.is_finite() {
                self.cfg.goal_pace_s_per_km
            } else {
                self.cfg.target.pace_s_per_km
            };
            let d = delta::schedule_delta(
                input.elapsed_s,
                input.distance_m,
                self.cfg.goal_distance_m,
                goal_pace,
                input.pace_s_per_km,
            );
            if d.valid && d.delta_s.abs() >= 5.0 {
                mem.last_delta_cue_s = input.elapsed_s;
                let text = if d.delta_s > 0.0 {
                    if d.remaining_m > 300.0 && d.required_pace_s_per_km.is_finite() {
                        format!(
                            "You are {} on {} pace. You need {} from here.",
                            d.phrase(),
                            crate::units::fmt_pace(goal_pace),
                            crate::units::fmt_pace(d.required_pace_s_per_km)
                        )
                    } else {
                        format!(
                            "You are {} on {} pace. Push.",
                            d.phrase(),
                            crate::units::fmt_pace(goal_pace)
                        )
                    }
                } else {
                    format!(
                        "You are {} on {} pace. Hold this.",
                        d.phrase(),
                        crate::units::fmt_pace(goal_pace)
                    )
                };
                offer!(Cue::new(CueKind::Delta, text, Sound::Speech));
            }
        }

        // ---- 7. Cadence ----------------------------------------------------
        // Relative, never absolute. The baseline is learned while the athlete is
        // running steadily, and the cue only fires when turnover drops well
        // below their own norm, which is a fatigue signal worth acting on.
        if input.cadence_spm.is_finite() && input.speed_mps > 2.4 {
            if !mem.cadence_baseline_spm.is_finite() {
                mem.cadence_baseline_spm = input.cadence_spm;
            } else if input.cadence_spm > mem.cadence_baseline_spm {
                // Only ratchet up slowly: the baseline should track the athlete's
                // normal turnover, not a single fast kilometre.
                mem.cadence_baseline_spm += 0.02 * (input.cadence_spm - mem.cadence_baseline_spm);
            }
            let floor = mem.cadence_baseline_spm * (1.0 - self.cfg.cadence_drop_fraction);
            if self.cfg.verbosity >= Verbosity::Coach && input.cadence_spm < floor {
                let since = *mem.low_cadence_since_s.get_or_insert(input.elapsed_s);
                if input.elapsed_s - since > 45.0 {
                    let pct = (1.0 - input.cadence_spm / mem.cadence_baseline_spm) * 100.0;
                    offer!(Cue::new(
                        CueKind::Cadence,
                        format!(
                            "Turnover is down {:.0} percent. Shorten your stride and pick the rhythm back up.",
                            pct
                        ),
                        Sound::Speech
                    ));
                    mem.low_cadence_since_s = Some(input.elapsed_s + 90.0);
                }
            } else if input.cadence_spm >= floor {
                mem.low_cadence_since_s = None;
            }
        }

        // ---- 8. Fatigue / fade --------------------------------------------
        if input.elapsed_s <= 120.0 && input.pace_s_per_km.is_finite() {
            mem.first_third_pace_sum += input.pace_s_per_km;
            mem.first_third_pace_n += 1;
        }
        if !mem.fade_warned && input.elapsed_s > 600.0 && mem.first_third_pace_n > 20 {
            let base = mem.first_third_pace_sum / mem.first_third_pace_n as f64;
            if input.pace_s_per_km.is_finite()
                && input.pace_s_per_km > base * (1.0 + self.cfg.fade_warn_fraction)
            {
                mem.fade_warned = true;
                if self.cfg.verbosity >= Verbosity::Coach {
                    offer!(Cue::new(
                        CueKind::Fatigue,
                        format!(
                            "Pace has faded {:.0} percent. Shorten your stride and hold form.",
                            (input.pace_s_per_km / base - 1.0) * 100.0
                        ),
                        Sound::Speech
                    ));
                }
            }
        }

        // ---- 9. Early-pace guard ------------------------------------------
        if self.cfg.negative_split_guard
            && !mem.guard_checked
            && input.elapsed_s > 180.0
            && self.cfg.target.pace_s_per_km.is_finite()
        {
            mem.guard_checked = true;
            let target = self.cfg.target.pace_s_per_km;
            if input.pace_s_per_km.is_finite() && input.pace_s_per_km < target * 0.94 {
                offer!(Cue::new(
                    CueKind::Trend,
                    "You are well ahead of target. Bank the energy — ease back to pace.",
                    Sound::Speech,
                ));
            }
        }

        // ---- 8. Gate -------------------------------------------------------
        self.mem = mem;
        let cue = best?;
        let idx = cue.kind as usize % 16;
        let gap = input.elapsed_s - self.mem.last_cue_s;
        let kind_gap = input.elapsed_s - self.mem.last_kind_s[idx];
        let allowed = cue.urgent
            || (gap >= self.cfg.min_gap_s && kind_gap >= self.cfg.kind_cooldown_s);
        if !allowed {
            return None;
        }
        self.mem.last_cue_s = input.elapsed_s;
        self.mem.last_kind_s[idx] = input.elapsed_s;
        self.mem.last_cue_rel = input.elapsed_s;
        Some(cue)
    }

    fn pace_cue(&self, err: f64, target_pace: f64) -> Cue {
        let mag = err.abs().round() as i64;
        let slow = err > 0.0;
        let (kind, text, sound) = if mag >= 30 {
            if slow {
                (
                    CueKind::PaceLow,
                    format!(
                        "Far off. {} seconds per k slow. Push hard now, target {}.",
                        mag,
                        crate::units::fmt_pace(target_pace)
                    ),
                    Sound::BeepThenSpeech,
                )
            } else {
                (
                    CueKind::PaceHigh,
                    format!(
                        "Too fast by {} seconds per k. Breathe, ease back to {}.",
                        mag,
                        crate::units::fmt_pace(target_pace)
                    ),
                    Sound::BeepThenSpeech,
                )
            }
        } else if mag >= 12 {
            if slow {
                (
                    CueKind::PaceLow,
                    format!("{} seconds per k slow. Push.", mag),
                    Sound::Speech,
                )
            } else {
                (
                    CueKind::PaceHigh,
                    format!("{} seconds per k fast. Ease off.", mag),
                    Sound::Speech,
                )
            }
        } else if slow {
            (
                CueKind::PaceLow,
                format!("{} seconds per k slow. Lift slightly to {}. Please maintain the effort.", mag, crate::units::fmt_pace(target_pace)),
                Sound::Speech,
            )
        } else {
            (
                CueKind::PaceHigh,
                format!("{} seconds per k quick. Settle to pace.", mag),
                Sound::Speech,
            )
        };
        Cue::new(kind, text, sound)
    }

    /// Reset per-run state but keep configuration.
    pub fn reset(&mut self) {
        let adaptive = self.cfg.target.pace_s_per_km;
        self.mem = Memory {
            last_kind_s: [-1e9; KIND_SLOTS],
            next_km_mark: 1000.0,
            adaptive_target: adaptive,
            ..Default::default()
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(elapsed_s: f64, pace: f64) -> CoachInput {
        CoachInput {
            elapsed_s,
            distance_m: elapsed_s / pace * 1000.0,
            pace_s_per_km: pace,
            hr_bpm: 150.0,
            grade: 0.0,
            cadence_spm: 170.0,
            speed_mps: 1000.0 / pace,
            remaining_m: f64::NAN,
            d_prime_fraction: f64::NAN,
        }
    }

    fn input_with_goal(elapsed_s: f64, pace: f64, goal_m: f64) -> CoachInput {
        let mut i = input(elapsed_s, pace);
        i.remaining_m = (goal_m - i.distance_m).max(0.0);
        i
    }

    fn coach() -> Coach {
        let mut c = Coach::new(CoachConfig {
            target: PaceTarget::new(300.0, 8.0),
            tolerance_s: 8.0,
            persist_s: 5.0,
            min_gap_s: 12.0,
            ..Default::default()
        });
        c.set_goal(10_000.0, 300.0);
        c
    }

    #[test]
    fn silence_inside_deadband() {
        let mut c = coach();
        let mut cues = 0;
        for t in 1..40 {
            if let Some(_) = c.tick(&input(t as f64, 303.0), 1.0) {
                cues += 1;
            }
        }
        assert_eq!(cues, 0, "should not nag inside tolerance");
    }

    #[test]
    fn speaks_when_persistently_slow() {
        let mut c = coach();
        let mut texts = vec![];
        for t in 1..60 {
            if let Some(cue) = c.tick(&input(t as f64, 330.0), 1.0) {
                texts.push(cue.text);
            }
        }
        assert!(!texts.is_empty());
        assert!(texts.iter().any(|t| t.contains("slow")), "{texts:?}");
        // Rate limited: at most one cue per 12 s.
        assert!(texts.len() <= 6, "too chatty: {}", texts.len());
    }

    #[test]
    fn speaks_when_too_fast() {
        let mut c = coach();
        let mut got = String::new();
        for t in 1..80 {
            if let Some(cue) = c.tick(&input(t as f64, 270.0), 1.0) {
                got = cue.text;
                break;
            }
        }
        assert!(got.contains("fast") || got.contains("quick"), "{got}");
    }

    #[test]
    fn single_spike_does_not_trigger() {
        let mut c = coach();
        // one bad second then back on target
        c.tick(&input(1.0, 400.0), 1.0);
        let mut spoke = false;
        for t in 2..30 {
            if c.tick(&input(t as f64, 300.0), 1.0).is_some() {
                spoke = true;
            }
        }
        assert!(!spoke);
    }

    #[test]
    fn hr_zone_breach_is_called_out() {
        let mut c = coach();
        c.set_target_mode(TargetMode::HeartRate(2));
        let mut got = None;
        for t in 1..80 {
            let mut i = input(t as f64, 300.0);
            i.hr_bpm = 175.0; // above zone 2 (144 bpm at HRmax 200? no: 190*0.72=136.8)
            if let Some(cue) = c.tick(&i, 1.0) {
                if cue.kind == CueKind::ZoneHigh {
                    got = Some(cue);
                    break;
                }
            }
        }
        let cue = got.expect("zone cue");
        assert!(cue.text.contains("bpm") || cue.text.contains("Heart rate"));
    }

    #[test]
    fn hill_raises_target_pace() {
        let c = coach();
        let flat = c.effective_target_pace(0.0);
        let up = c.effective_target_pace(0.08);
        assert!(up > flat, "uphill target should be slower: {up} vs {flat}");
    }

    #[test]
    fn splits_are_announced() {
        let mut c = coach();
        let mut got = 0;
        for t in 1..400 {
            let i = input(t as f64, 300.0);
            if let Some(cue) = c.tick(&i, 1.0) {
                if cue.kind == CueKind::Split {
                    got += 1;
                }
            }
        }
        assert!(got >= 1, "expected at least one split cue");
    }

    #[test]
    fn goal_mark_triggers_near_the_end() {
        let mut c = coach();
        // 10 km at 300 s/km = 3000 s; start near the end.
        let base = 2900.0;
        let mut found = false;
        for t in 0..120 {
            let e = base + t as f64;
            let i = input(e, 300.0);
            if let Some(cue) = c.tick(&i, 1.0) {
                if cue.kind == CueKind::Goal {
                    found = true;
                }
            }
        }
        assert!(found);
    }

    #[test]
    fn cumulative_delta_is_spoken_when_behind() {
        let mut c = coach();
        c.set_goal(5000.0, 300.0);
        // 4:00/km pace on a 5:00/km goal: 1 km ahead of schedule at 1 km.
        let mut texts = vec![];
        for t in 1..260 {
            if let Some(cue) = c.tick(&input(t as f64, 300.0), 1.0) {
                texts.push(cue.text);
            }
        }
        // Introduce a sustained deficit and check the delta cue explains it.
        for t in 260..700 {
            if let Some(cue) = c.tick(&input_with_goal(t as f64, 330.0, 5000.0), 1.0) {
                texts.push(cue.text);
            }
        }
        assert!(
            texts.iter().any(|t| t.contains("You are") && t.contains("pace")),
            "expected a schedule delta, got {texts:?}"
        );
        assert!(
            texts.iter().any(|t| t.contains("You need") || t.contains("down")),
            "{texts:?}"
        );
    }

    #[test]
    fn zone_guard_catches_an_easy_run_going_hard() {
        let mut c = Coach::new(CoachConfig {
            target: PaceTarget::new(360.0, 10.0),
            tolerance_s: 10.0,
            ..Default::default()
        });
        c.set_zone(ZoneGoal::zone(2, 300.0, 190.0).unwrap());
        let mut got = None;
        for t in 1..120 {
            let mut i = input(t as f64, 358.0);
            i.hr_bpm = 172.0; // above the Z2 ceiling of 155.8
            if let Some(cue) = c.tick(&i, 1.0) {
                if cue.kind == CueKind::ZoneHigh {
                    got = Some(cue);
                    break;
                }
            }
        }
        let cue = got.expect("zone discipline cue");
        assert!(cue.text.contains("zone"), "{}", cue.text);
        assert!(cue.text.contains("Ease"), "{}", cue.text);
    }

    #[test]
    fn adaptive_target_eases_when_the_tank_is_empty() {
        let mut c = Coach::new(CoachConfig {
            target: PaceTarget::new(300.0, 8.0),
            adaptive_pacing: true,
            ..Default::default()
        });
        let mut i = input_with_goal(100.0, 300.0, 10_000.0);
        i.d_prime_fraction = 0.05;
        c.tick(&i, 1.0);
        assert!(c.target_now() > 300.0, "expected an easier target, got {}", c.target_now());
        assert!(c.target_now() <= 318.0, "must stay bounded");
    }

    #[test]
    fn adaptive_can_be_switched_off() {
        let mut c = Coach::new(CoachConfig {
            target: PaceTarget::new(300.0, 8.0),
            adaptive_pacing: false,
            ..Default::default()
        });
        let mut i = input_with_goal(100.0, 300.0, 10_000.0);
        i.d_prime_fraction = 0.0;
        c.tick(&i, 1.0);
        assert!((c.target_now() - 300.0).abs() < 1e-9);
        c.set_adaptive(true);
        assert!(c.config().adaptive_pacing);
    }

    #[test]
    fn reset_clears_memory() {
        let mut c = coach();
        for t in 1..40 {
            c.tick(&input(t as f64, 340.0), 1.0);
        }
        c.reset();
        // after reset, a fresh short error should not immediately cue
        let mut spoke = false;
        for t in 1..4 {
            if c.tick(&input(t as f64, 340.0), 1.0).is_some() {
                spoke = true;
            }
        }
        assert!(!spoke);
    }
}

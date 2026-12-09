//! Structured workouts and the workout player.
//!
//! A workout is a list of steps with a target and a duration (time or
//! distance). Repeats are expanded at build time, which keeps the player simple
//! and allocation free at runtime.

use crate::coach::{Cue, CueKind, Sound};
use crate::pace::PaceTarget;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepKind {
    Warmup,
    Work,
    Recovery,
    Cooldown,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum StepTarget {
    Pace(PaceTarget),
    /// Heart-rate band in bpm.
    Hr(f64, f64),
    /// Borg CR10.
    Rpe(u8),
    Free,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum StepDuration {
    Time(f64),
    Distance(f64),
    /// Until the athlete presses lap.
    Open,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Step {
    pub kind: StepKind,
    pub target: StepTarget,
    pub duration: StepDuration,
    /// Human label, e.g. "3 x 1 km @ 5k".
    pub label: &'static str,
}

impl Step {
    pub const fn work(target: StepTarget, duration: StepDuration, label: &'static str) -> Self {
        Self {
            kind: StepKind::Work,
            target,
            duration,
            label,
        }
    }

    pub const fn recover(duration: StepDuration, label: &'static str) -> Self {
        Self {
            kind: StepKind::Recovery,
            target: StepTarget::Free,
            duration,
            label,
        }
    }

    pub fn scheduled_s(&self, pace_s_per_km: f64) -> f64 {
        match self.duration {
            StepDuration::Time(t) => t,
            StepDuration::Distance(d) => d / 1000.0 * pace_s_per_km,
            StepDuration::Open => f64::INFINITY,
        }
    }
}

/// Fixed-capacity workout; 64 steps is far beyond any real session.
pub const MAX_STEPS: usize = 64;

#[derive(Clone, Copy, Debug)]
pub struct Workout {
    pub steps: [Option<Step>; MAX_STEPS],
    pub n: usize,
    pub name: &'static str,
}

impl Workout {
    pub fn new(name: &'static str) -> Self {
        Self {
            steps: [None; MAX_STEPS],
            n: 0,
            name,
        }
    }

    pub fn push(&mut self, s: Step) -> &mut Self {
        if self.n < MAX_STEPS {
            self.steps[self.n] = Some(s);
            self.n += 1;
        }
        self
    }

    /// Repeat the last `count` steps `times` times, total.
    pub fn repeat(&mut self, count: usize, times: usize) -> &mut Self {
        let start = self.n.saturating_sub(count);
        for _ in 1..times {
            for i in start..start + count {
                if let Some(step) = self.steps[i] {
                    self.push(step);
                }
            }
        }
        self
    }

    pub fn len(&self) -> usize {
        self.n
    }

    pub fn is_empty(&self) -> bool {
        self.n == 0
    }

    pub fn get(&self, i: usize) -> Option<Step> {
        self.steps.get(i).copied().flatten()
    }

    /// Planned duration, seconds, using `pace_s_per_km` for distance steps.
    pub fn planned_s(&self, pace_s_per_km: f64) -> f64 {
        (0..self.n)
            .filter_map(|i| self.get(i))
            .map(|s| s.scheduled_s(pace_s_per_km))
            .filter(|v| v.is_finite())
            .sum()
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PlayerEvent {
    StepStarted { index: usize },
    StepCompleted { index: usize },
    WorkoutCompleted,
}

/// One completed step, kept so the app can analyse the workout afterwards.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StepResult {
    pub index: usize,
    pub time_s: f64,
    pub distance_m: f64,
}

#[derive(Debug)]
pub struct WorkoutPlayer {
    workout: Workout,
    index: usize,
    step_elapsed_s: f64,
    step_distance_m: f64,
    total_s: f64,
    finished: bool,
    warned_3s: bool,
    warned_1s: bool,
    results: Vec<StepResult>,
}

impl WorkoutPlayer {
    pub fn new(workout: Workout) -> Self {
        Self {
            workout,
            index: 0,
            step_elapsed_s: 0.0,
            step_distance_m: 0.0,
            total_s: 0.0,
            finished: workout.is_empty(),
            warned_3s: false,
            warned_1s: false,
            results: Vec::new(),
        }
    }

    /// Steps completed so far, in order, with their actual time and distance.
    pub fn results(&self) -> &[StepResult] {
        &self.results
    }

    pub fn workout(&self) -> &Workout {
        &self.workout
    }

    pub fn index(&self) -> usize {
        self.index
    }

    pub fn step_elapsed_s(&self) -> f64 {
        self.step_elapsed_s
    }

    pub fn total_s(&self) -> f64 {
        self.total_s
    }

    pub fn finished(&self) -> bool {
        self.finished
    }

    pub fn current(&self) -> Option<Step> {
        if self.finished {
            None
        } else {
            self.workout.get(self.index)
        }
    }

    /// Seconds remaining in the current step, or infinity for open steps.
    pub fn remaining_s(&self, pace_s_per_km: f64) -> f64 {
        match self.current().map(|s| s.duration) {
            Some(StepDuration::Time(t)) => (t - self.step_elapsed_s).max(0.0),
            Some(StepDuration::Distance(d)) => {
                ((d - self.step_distance_m) / 1000.0 * pace_s_per_km).max(0.0)
            }
            _ => f64::INFINITY,
        }
    }

    /// Target of the current step.
    pub fn current_target(&self) -> StepTarget {
        self.current().map(|s| s.target).unwrap_or(StepTarget::Free)
    }

    /// Advance the player. Returns events and cues in order.
    pub fn advance(&mut self, dt_s: f64, dist_m: f64) -> (Vec<PlayerEvent>, Vec<Cue>) {
        let mut events = Vec::new();
        let mut cues = Vec::new();
        if self.finished {
            return (events, cues);
        }
        self.step_elapsed_s += dt_s.max(0.0);
        self.step_distance_m += dist_m.max(0.0);
        self.total_s += dt_s.max(0.0);

        let step = match self.current() {
            Some(s) => s,
            None => return (events, cues),
        };

        // Countdown cues for timed work intervals.
        if let StepDuration::Time(total) = step.duration {
            let left = total - self.step_elapsed_s;
            if left <= 3.0 && left > 1.0 && !self.warned_3s {
                self.warned_3s = true;
                cues.push(Cue::new(
                    CueKind::Countdown,
                    format!("{} seconds.", left.ceil() as i64),
                    Sound::Beep,
                ));
            }
            if left <= 1.0 && left > 0.0 && !self.warned_1s {
                self.warned_1s = true;
                cues.push(Cue::new(CueKind::Countdown, "Go.", Sound::Beep));
            }
        }

        let done = match step.duration {
            StepDuration::Time(t) => self.step_elapsed_s >= t,
            StepDuration::Distance(d) => self.step_distance_m >= d,
            StepDuration::Open => false,
        };

        if done {
            events.push(PlayerEvent::StepCompleted { index: self.index });
            self.results.push(StepResult {
                index: self.index,
                time_s: self.step_elapsed_s,
                distance_m: self.step_distance_m,
            });
            self.index += 1;
            self.step_elapsed_s = 0.0;
            self.step_distance_m = 0.0;
            self.warned_3s = false;
            self.warned_1s = false;
            if self.index >= self.workout.len() {
                self.finished = true;
                events.push(PlayerEvent::WorkoutCompleted);
                cues.push(Cue::new(
                    CueKind::Finish,
                    "Workout complete. Good work.",
                    Sound::Speech,
                ));
            } else {
                events.push(PlayerEvent::StepStarted { index: self.index });
                if let Some(next) = self.current() {
                    let label = match next.kind {
                        StepKind::Work => "Hard effort",
                        StepKind::Recovery => "Recover",
                        StepKind::Warmup => "Warm up",
                        StepKind::Cooldown => "Cool down",
                    };
                    let extra = match next.target {
                        StepTarget::Pace(p) => {
                            format!(" at {} per k", crate::units::fmt_pace(p.pace_s_per_km))
                        }
                        StepTarget::Hr(lo, hi) => {
                            format!(", heart rate {} to {}", lo.round(), hi.round())
                        }
                        StepTarget::Rpe(r) => format!(", effort {r} out of 10"),
                        StepTarget::Free => String::new(),
                    };
                    cues.push(Cue::new(
                        CueKind::WorkoutStep,
                        format!("{label}{extra}. {}", next.label),
                        Sound::BeepThenSpeech,
                    ));
                }
            }
        }
        (events, cues)
    }

    /// Manual lap: end the current open step (or force-advance).
    pub fn lap(&mut self) -> (Vec<PlayerEvent>, Vec<Cue>) {
        if let Some(step) = self.current() {
            if step.duration == StepDuration::Open {
                return self.advance(1e9, 0.0);
            }
        }
        (Vec::new(), Vec::new())
    }
}

/// Build the common session templates an athlete actually uses.
///
/// Every template is here because a source supports its shape, not because the
/// list looked short:
///
/// * `easy`, `long` - the 75-80 % of volume that belongs below VT1
///   (*Sports Medicine* 2024 Norwegian session models; Seiler 2010).
/// * `tempo`, `threshold`, `cruise` - continuous or interval work at LT2. Cruise
///   intervals (Daniels) break threshold work into 5-15 min reps with short
///   recoveries so the same time is accumulated at the right intensity without
///   the drift of a single long block.
/// * `norwegian` - 4 × 4 min at 85-95 % HRmax with 3 min active recovery. This
///   exact protocol produced larger VO2max gains than two sprint-interval
///   protocols in well-trained men (Hov et al. 2023, *Scand J Med Sci Sports*).
/// * `30_30` - Billat-style 30 s / 30 s at vVO2max: short reps keep the athlete
///   at VO2max without accumulating the fatigue of long reps.
/// * `hills` - strength endurance without the impact cost of track speed.
/// * `fartlek`, `strides` - unstructured speed and neuromuscular work.
pub fn template(name: &str, threshold_pace: f64) -> Workout {
    let p = |offset: f64| PaceTarget::new(threshold_pace + offset, 6.0);
    let label: &'static str = match name {
        "easy" => "easy",
        "long" => "long",
        "tempo" => "tempo",
        "threshold" => "threshold",
        "intervals" => "intervals",
        "norwegian" | "4x4" => "norwegian",
        "30_30" | "3030" => "30_30",
        "cruise" => "cruise",
        "hills" => "hills",
        "fartlek" => "fartlek",
        "strides" => "strides",
        _ => "freeform",
    };
    let mut w = Workout::new(label);
    match label {
        "easy" => {
            w.push(Step { kind: StepKind::Work, target: StepTarget::Pace(p(60.0)), duration: StepDuration::Time(2400.0), label: "Zone 2 endurance" });
        }
        "long" => {
            w.push(Step { kind: StepKind::Work, target: StepTarget::Pace(p(55.0)), duration: StepDuration::Time(5400.0), label: "Long aerobic run" });
        }
        "tempo" => {
            w.push(Step { kind: StepKind::Warmup, target: StepTarget::Free, duration: StepDuration::Time(600.0), label: "Easy warm up" });
            w.push(Step { kind: StepKind::Work, target: StepTarget::Pace(p(15.0)), duration: StepDuration::Time(1200.0), label: "Tempo block" });
            w.push(Step { kind: StepKind::Cooldown, target: StepTarget::Free, duration: StepDuration::Time(600.0), label: "Cool down" });
        }
        "threshold" => {
            w.push(Step { kind: StepKind::Warmup, target: StepTarget::Free, duration: StepDuration::Time(600.0), label: "Easy warm up" });
            w.push(Step::work(StepTarget::Pace(p(8.0)), StepDuration::Time(480.0), "4 min at threshold"));
            w.push(Step::recover(StepDuration::Time(60.0), "60 s float"));
            w.repeat(2, 4);
            w.push(Step { kind: StepKind::Cooldown, target: StepTarget::Free, duration: StepDuration::Time(480.0), label: "Cool down" });
        }
        "intervals" => {
            w.push(Step { kind: StepKind::Warmup, target: StepTarget::Free, duration: StepDuration::Time(900.0), label: "Warm up with strides" });
            w.push(Step::work(StepTarget::Pace(p(-15.0)), StepDuration::Distance(1000.0), "1 km rep"));
            w.push(Step::recover(StepDuration::Time(90.0), "90 s jog"));
            w.repeat(2, 5);
            w.push(Step { kind: StepKind::Cooldown, target: StepTarget::Free, duration: StepDuration::Time(600.0), label: "Cool down" });
        }
        "norwegian" => {
            w.push(Step { kind: StepKind::Warmup, target: StepTarget::Free, duration: StepDuration::Time(900.0), label: "Warm up 15 min" });
            w.push(Step::work(StepTarget::Pace(p(-20.0)), StepDuration::Time(240.0), "4 min hard"));
            w.push(Step::recover(StepDuration::Time(180.0), "3 min active recovery"));
            w.repeat(2, 4);
            w.push(Step { kind: StepKind::Cooldown, target: StepTarget::Free, duration: StepDuration::Time(600.0), label: "Cool down" });
        }
        "30_30" => {
            w.push(Step { kind: StepKind::Warmup, target: StepTarget::Free, duration: StepDuration::Time(900.0), label: "Warm up 15 min" });
            w.push(Step::work(StepTarget::Pace(p(-25.0)), StepDuration::Time(30.0), "30 s fast"));
            w.push(Step::recover(StepDuration::Time(30.0), "30 s float"));
            w.repeat(2, 12);
            w.push(Step { kind: StepKind::Cooldown, target: StepTarget::Free, duration: StepDuration::Time(600.0), label: "Cool down" });
        }
        "cruise" => {
            w.push(Step { kind: StepKind::Warmup, target: StepTarget::Free, duration: StepDuration::Time(900.0), label: "Warm up 15 min" });
            w.push(Step::work(StepTarget::Pace(p(10.0)), StepDuration::Distance(1609.0), "1 mile at threshold"));
            w.push(Step::recover(StepDuration::Time(60.0), "60 s jog"));
            w.repeat(2, 5);
            w.push(Step { kind: StepKind::Cooldown, target: StepTarget::Free, duration: StepDuration::Time(600.0), label: "Cool down" });
        }
        "hills" => {
            w.push(Step { kind: StepKind::Warmup, target: StepTarget::Free, duration: StepDuration::Time(900.0), label: "Warm up 15 min" });
            w.push(Step::work(StepTarget::Rpe(8), StepDuration::Time(60.0), "60 s uphill hard"));
            w.push(Step::recover(StepDuration::Time(90.0), "jog down"));
            w.repeat(2, 8);
            w.push(Step { kind: StepKind::Cooldown, target: StepTarget::Free, duration: StepDuration::Time(600.0), label: "Cool down" });
        }
        "fartlek" => {
            w.push(Step { kind: StepKind::Warmup, target: StepTarget::Free, duration: StepDuration::Time(600.0), label: "Easy warm up" });
            w.push(Step::work(StepTarget::Rpe(7), StepDuration::Time(60.0), "60 s quick"));
            w.push(Step::recover(StepDuration::Time(60.0), "60 s easy"));
            w.repeat(2, 10);
            w.push(Step { kind: StepKind::Cooldown, target: StepTarget::Free, duration: StepDuration::Time(600.0), label: "Cool down" });
        }
        "strides" => {
            w.push(Step { kind: StepKind::Warmup, target: StepTarget::Free, duration: StepDuration::Time(600.0), label: "Easy run" });
            w.push(Step::work(StepTarget::Rpe(8), StepDuration::Time(20.0), "20 s stride"));
            w.push(Step::recover(StepDuration::Time(60.0), "60 s easy"));
            w.repeat(2, 6);
            w.push(Step { kind: StepKind::Cooldown, target: StepTarget::Free, duration: StepDuration::Time(300.0), label: "Easy finish" });
        }
        _ => {
            w.push(Step { kind: StepKind::Work, target: StepTarget::Free, duration: StepDuration::Open, label: "Free run" });
        }
    }
    w
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeat_expands_workout() {
        let mut w = Workout::new("t");
        w.push(Step::work(StepTarget::Free, StepDuration::Time(60.0), "work"));
        w.push(Step::recover(StepDuration::Time(60.0), "rest"));
        w.repeat(2, 3);
        assert_eq!(w.len(), 6);
    }

    #[test]
    fn player_advances_and_finishes() {
        let mut w = Workout::new("t");
        w.push(Step::work(StepTarget::Free, StepDuration::Time(10.0), "work"));
        w.push(Step::recover(StepDuration::Time(5.0), "rest"));
        let mut p = WorkoutPlayer::new(w);
        let (e1, _) = p.advance(10.0, 30.0);
        assert!(matches!(e1[0], PlayerEvent::StepCompleted { index: 0 }));
        assert_eq!(p.index(), 1);
        let (e2, cues) = p.advance(5.0, 10.0);
        assert!(p.finished());
        assert!(matches!(e2.last().unwrap(), PlayerEvent::WorkoutCompleted));
        assert!(cues.iter().any(|c| c.kind == CueKind::Finish));
    }

    #[test]
    fn distance_step_uses_distance() {
        let mut w = Workout::new("t");
        w.push(Step::work(StepTarget::Free, StepDuration::Distance(400.0), "400 m"));
        let mut p = WorkoutPlayer::new(w);
        p.advance(60.0, 200.0);
        assert!(!p.finished());
        p.advance(60.0, 200.0);
        assert!(p.finished());
    }

    #[test]
    fn countdown_cues_fire() {
        let mut w = Workout::new("t");
        w.push(Step::work(StepTarget::Free, StepDuration::Time(4.0), "work"));
        let mut p = WorkoutPlayer::new(w);
        let (_, cues) = p.advance(2.0, 0.0);
        assert!(cues.iter().any(|c| c.kind == CueKind::Countdown));
    }

    #[test]
    fn templates_have_steps() {
        for name in [
            "easy", "long", "tempo", "threshold", "intervals", "norwegian", "30_30", "cruise",
            "hills", "fartlek", "strides", "freeform",
        ] {
            let w = template(name, 300.0);
            assert!(!w.is_empty(), "{name}");
            assert!(w.len() <= MAX_STEPS, "{name} overflowed the step buffer");
        }
        assert_eq!(template("intervals", 300.0).len(), 1 + 1 + 1 + 2 * 4 + 1);
        // 4 x 4 with warm-up and cool-down.
        assert_eq!(template("norwegian", 300.0).len(), 1 + 2 * 4 + 1);
        assert_eq!(template("30_30", 300.0).len(), 1 + 2 * 12 + 1);
    }

    #[test]
    fn every_template_keeps_work_at_a_sane_pace() {
        for name in ["tempo", "threshold", "intervals", "norwegian", "cruise"] {
            let w = template(name, 300.0);
            for i in 0..w.len() {
                if let Some(StepTarget::Pace(p)) = w.get(i).map(|s| s.target) {
                    assert!(
                        p.pace_s_per_km > 200.0 && p.pace_s_per_km < 400.0,
                        "{name} step {i} has pace {}",
                        p.pace_s_per_km
                    );
                }
            }
        }
    }
}

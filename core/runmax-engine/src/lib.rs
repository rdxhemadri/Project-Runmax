//! Runmax engine.
//!
//! A dependency-free, `#![forbid(unsafe_code)]` training engine that does the
//! whole job of a running watch: filter GNSS, keep pace/grade/zone state, run a
//! closed-loop voice coach, play structured workouts, accumulate load, and write
//! GPX. The Android app is a thin shell over [`Session::command`].
//!
//! Design constraints, in priority order:
//!
//! 1. **Correct under noise.** Every estimator has a stated window and a test.
//! 2. **Cheap.** No allocation in the per-fix path except the cue strings that
//!    are actually spoken; fixed-size buffers elsewhere.
//! 3. **Portable.** No libc, no threads, no filesystem, no clock: the caller
//!    supplies time, and persistence is the caller's job.
//! 4. **Auditable.** Every formula cites its source in a doc comment.

#![forbid(unsafe_code)]
#![deny(clippy::float_cmp)]

pub mod analysis;
pub mod coach;
pub mod delta;
pub mod estimate;
pub mod filter;
pub mod geo;
pub mod intensity;
pub mod load;
pub mod pace;
pub mod readiness;
pub mod recap;
pub mod record;
pub mod segment;
pub mod session;
pub mod sport;
pub mod units;
pub mod vdot;
pub mod workout;
pub mod zones;

pub use analysis::{best_efforts, power_curve, BestEffort, WorkoutReport};
pub use coach::{Coach, CoachConfig, CoachInput, Cue, CueKind, Sound, TargetMode, Verbosity};
pub use delta::{PaceDelta, DPrime};
pub use estimate::{estimated_cadence, estimated_hr, vdot_from_threshold_pace};
pub use filter::{CleanFix, FilterConfig, MotionState, RawFix, TrackFilter};
pub use intensity::{IntensityPreset, ZoneGoal};
pub use load::{critical_speed, riegel, FitnessModel, Sex};
pub use pace::{GapModel, GradeEstimator, PaceSmoother, PaceTarget};
pub use readiness::{readiness, HrvDay, Readiness, ReadinessBand};
pub use recap::{Period, Recap, RunRecord};
pub use record::{Activity, Sample, Split, Summary};
pub use segment::{downsample, match_track, Segment, SegmentMatch};
pub use session::{Athlete, Hud, Session};
pub use sport::{Metric, Sport};
pub use vdot::TrainingPaces;
pub use workout::{
    template, Step, StepDuration, StepKind, StepResult, StepTarget, Workout, WorkoutPlayer,
};
pub use zones::{Zone, ZonePreset, ZoneTime, Zones};

/// Engine version, surfaced to the app so a log line says which build produced
/// a session.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

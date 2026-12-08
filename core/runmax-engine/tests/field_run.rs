//! End-to-end simulation of a recorded run through the public command surface.
//!
//! This is the test that matters most: it feeds realistic 1 Hz GPS fixes, a
//! heart rate stream and step counts into the same entry point Android uses, and
//! asserts the coach behaves the way a runner would want. No device, no mocks of
//! internals, no access to private state.

use runmax_engine::session::Session;
use runmax_engine::Athlete;

/// Build a fix on a straight eastbound line.
fn fix(t_s: f64, lat: f64, lon: f64, speed: f64, acc: f64) -> String {
    format!(
        "fix t:{} lat:{:.7} lon:{:.7} alt:{:.2} speed:{:.3} acc:{:.1}",
        (t_s * 1000.0) as i64,
        lat,
        lon,
        20.0,
        speed,
        acc
    )
}

fn run_session(speeds: &[f64], target_pace: f64) -> (Session, Vec<String>, Vec<f64>) {
    let mut s = Session::new(Athlete::default());
    s.command(&format!(
        "config maxhr:190 resthr:52 pace:300 weight:70 preset:nor5; start t:0 target:{} verbosity:2",
        target_pace
    ));
    let mut lat = 51.5;
    let mut cues = Vec::new();
    let mut paces = Vec::new();
    for (i, speed) in speeds.iter().enumerate() {
        let t = i as f64 + 1.0;
        // ~ speed metres per second of northing.
        lat += speed / 111_320.0;
        let out = s.command(&fix(t, lat, -0.12, *speed, 6.0));
        for line in out.lines() {
            if let Some(rest) = line.strip_prefix("cue|") {
                let mut parts = rest.splitn(3, '|');
                let _sound = parts.next();
                let _prio = parts.next();
                if let Some(text) = parts.next() {
                    cues.push(text.to_string());
                }
            }
        }
        paces.push(1000.0 / speed);
    }
    (s, cues, paces)
}

#[test]
fn a_runner_held_on_target_is_not_nagged() {
    // 300 s/km = 3.333 m/s for 10 minutes.
    let speeds = vec![3.333; 600];
    let (s, cues, _) = run_session(&speeds, 300.0);
    let chatter: Vec<&String> = cues
        .iter()
        .filter(|c| c.contains("slow") || c.contains("fast") || c.contains("quick"))
        .collect();
    assert!(
        chatter.is_empty(),
        "a steady run must be silent about pace, got {chatter:?}"
    );
    let km = s.hud().distance_m;
    assert!((km - 2000.0).abs() < 60.0, "distance {km}");
}

#[test]
fn a_runner_drifting_slow_gets_corrected_with_magnitude() {
    // First 120 s on target, then 30 s/km slow for 4 minutes.
    let mut speeds = vec![3.333; 120];
    let slow = 1000.0 / 330.0;
    speeds.extend(std::iter::repeat(slow).take(240));
    let (_, cues, _) = run_session(&speeds, 300.0);
    let corrections: Vec<&String> = cues.iter().filter(|c| c.contains("slow")).collect();
    assert!(
        !corrections.is_empty(),
        "expected a slow correction, got {cues:?}"
    );
    // The number spoken must reflect the real error (~30 s/km), not a fixed phrase.
    let with_number = corrections
        .iter()
        .any(|c| c.contains("30") || c.contains("29") || c.contains("31"));
    assert!(with_number, "cue should name the size of the error: {corrections:?}");
}

#[test]
fn running_too_fast_is_called_out_and_settles() {
    let fast = 1000.0 / 270.0; // 4:30/km against a 5:00 target
    let speeds = vec![fast; 240];
    let (_, cues, _) = run_session(&speeds, 300.0);
    let fast_cues: Vec<&String> = cues
        .iter()
        .filter(|c| c.contains("fast") || c.contains("quick") || c.contains("Ease"))
        .collect();
    assert!(!fast_cues.is_empty(), "expected an ease-off cue, got {cues:?}");
}

#[test]
fn kilometre_splits_are_announced_with_time() {
    let speeds = vec![3.333; 400];
    let (_, cues, _) = run_session(&speeds, 300.0);
    let splits: Vec<&String> = cues.iter().filter(|c| c.contains("Kilometre")).collect();
    assert!(!splits.is_empty(), "no split announced: {cues:?}");
    // A split fires on crossing the mark, so the credited distance (and thus the
    // split time) can be a second or two long. The format is what matters.
    assert!(
        splits[0].starts_with("Kilometre 1 in 5:0"),
        "split should state the time, got {}",
        splits[0]
    );
}

#[test]
fn gps_noise_and_bad_fixes_do_not_corrupt_the_run() {
    let mut s = Session::new(Athlete::default());
    s.command("config pace:300; start t:0 target:300");
    let mut lat = 51.5;
    for i in 1..=120 {
        lat += 3.333 / 111_320.0;
        // Every fifth fix is a 60 m outlier with terrible accuracy.
        if i % 5 == 0 {
            s.command(&format!(
                "fix t:{} lat:{:.7} lon:-0.1195 alt:20 speed:9 acc:80",
                i * 1000,
                lat
            ));
        } else {
            s.command(&fix(i as f64, lat, -0.12, 3.333, 6.0));
        }
    }
    let d = s.hud().distance_m;
    assert!(d > 300.0 && d < 450.0, "distance should track ~400 m, got {d}");
}

#[test]
fn workout_advances_and_finishes() {
    let mut s = Session::new(Athlete::default());
    s.command("config pace:300; start t:0 target:300 verbosity:1 workout:intervals");
    let mut lat = 51.5;
    let mut saw_finish = false;
    // 30 minutes at 3.3 m/s is enough for warm-up, reps and cool-down.
    for i in 1..=3600 {
        lat += 3.3 / 111_320.0;
        let out = s.command(&fix(i as f64, lat, -0.12, 3.3, 5.0));
        if out.contains("Workout complete") {
            saw_finish = true;
            break;
        }
    }
    assert!(saw_finish, "the interval workout should complete");
}

#[test]
fn stop_produces_a_summary_and_gpx() {
    let mut s = Session::new(Athlete::default());
    s.command("config pace:300 weight:70; start t:0 target:300");
    let mut lat = 51.5;
    for i in 1..=200 {
        lat += 3.333 / 111_320.0;
        s.command(&fix(i as f64, lat, -0.12, 3.333, 6.0));
    }
    let out = s.command("stop");
    assert!(out.contains("summary|"), "{out}");
    assert!(out.contains("dist="), "{out}");

    let gpx = s.command("gpx 2026-12-08T06:00:00Z");
    assert!(gpx.contains("<trkpt"), "gpx missing track points");
    assert!(gpx.contains("</gpx>"));
}

#[test]
fn protocol_is_defensive_against_bad_input() {
    let mut s = Session::new(Athlete::default());
    // NaN coordinates, backwards time, missing fields, unknown verbs.
    assert!(!s.command("fix t:1000 lat:NaN lon:NaN").contains("panic"));
    assert!(!s.command("fix t:5 lat:51 lon:0").contains("panic"));
    assert!(!s.command("wibble").contains("panic"));
    assert!(s.command("wibble").contains("err"));
}

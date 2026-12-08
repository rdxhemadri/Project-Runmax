# Runmax

A lightweight running app with a **live voice coach**: it watches your pace
against a target and tells you, in real time, how far off you are and what to do
about it — the way a motorsport delta tells a driver where the lap is going.

* Rust engine, tiny Android shell, **2.2 MB APK**, **Android 7.0 (API 24)** and up.
* No Play Services, no analytics, no ads, **no INTERNET permission**: it cannot
  phone home because it cannot reach the network.
* All the training analysis you would expect from a paid running subscription —
  GAP, zones, Relative Effort, Fitness & Freshness, load, race predictions,
  session-spike warnings — implemented from published sports science, offline.
* Everything is tested: **77 Rust tests**, including end-to-end simulations of a
  real 1 Hz GPS run.

## Why this exists

`com.strava_492.11.xapk` was reviewed in depth (see
[`docs/01-strava-492.11-analysis.md`](docs/01-strava-492.11-analysis.md)). Two
findings drove this project:

1. Strava's audio is **event-triggered**: split summaries, lap calls, route
   alerts and segment chimes — and it is switched off during structured
   workouts. There is no continuous closed-loop pacing coach.
2. Its analysis features are gated behind a subscription but are all
   reproducible from physiology: GAP, zones, load, predictions. The paywall is a
   product decision, not a technical boundary.

Runmax keeps the useful parts, drops the 176 MB of maps/social/telemetry, and
adds the coach.

## What the coach does

| Situation | What you hear |
|---|---|
| Steady on target | nothing (a deadband of 8 s/km and a 12 s rate limit) |
| 12 s/km slow, sustained 5 s | "12 seconds per k slow. Pick it up." |
| 40 s/km slow | double beep, then "Far off. 40 seconds per k slow. Push hard now, target 5:00." |
| Drifting | "You are losing 4 seconds per k per minute. Push now." |
| Hill | target switches to grade-adjusted pace, then "Climb ahead. Target pace is now 5:24 per k to hold effort." |
| HR above the chosen zone for 20 s | "Heart rate 8 above zone 3. Ease off a little." |
| Turnover 8 % below *your own* baseline | "Turnover is down 9 percent. Shorten your stride…" |
| Each kilometre | "Kilometre 3 in 5:04, 4 seconds off the back." |
| 500 m to go | "500 metres to go. On pace for 24:12." |
| Interval ending | "3 seconds." → "Go." → next step with its target |

Presets: `minimal` (splits + zone breaches only), `standard`, `coach`, `chatty`.
Target modes: pace band, heart-rate zone, free run. Workouts: `easy`, `tempo`,
`5 × 1 km`.

The evidence behind every threshold (deadband size, persistence, HR lag,
cadence policy, zone tables, ACWR caveat) is documented with sources in
[`docs/03-coaching-science.md`](docs/03-coaching-science.md).

## Build

```bash
# 1. Engine tests — no Android toolchain required
cd core && cargo test

# 2. APK (needs JDK 17, Android SDK + NDK 27, Rust targets)
rustup target add aarch64-linux-android armv7-linux-androideabi x86_64-linux-android
echo "sdk.dir=$ANDROID_HOME" > local.properties
gradle assembleDebug
# app/build/outputs/apk/debug/app-debug.apk
```

Gradle invokes cargo for all three ABIs and copies `librunmax.so` into
`jniLibs`; there is no manual step.

## Layout

```
core/runmax-engine/   pure Rust: filter, pace, zones, coach, workout, load,
                      readiness, record (GPX/CSV), session (command protocol)
core/runmax-jni/      JNI + C ABI bridge (3 entry points, one string protocol)
app/                  Kotlin shell: Activity, foreground service, TTS, settings
docs/                 artefact review, feature parity, coaching science, architecture
```

## Status

Working: recording with GNSS filtering and auto-pause, live coach with voice,
structured workouts, GPX/CSV export, zone models, load/readiness maths, and the
full Android build.

Not yet: on-device history (best efforts, fitness trend), BLE heart-rate pair
UI, barometric altitude, release signing, local segment matching. The APK was
built and inspected but **not run on a physical device** in this environment —
see the limitations section of
[`docs/04-architecture.md`](docs/04-architecture.md).

## Licence

MIT. No Strava code, assets, data or trademarks are used; feature behaviour was
implemented from public sports-science literature and open formats.

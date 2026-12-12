# Runmax

A lightweight running app with a **live voice coach** that behaves like a
motorsport delta: it knows what the schedule says you should have covered by now,
how much anaerobic reserve you have left, and it tells you — in seconds, out
loud — whether to **push, hold, or ease**.

* Rust engine, tiny Android shell, **475 KB arm64 APK** (1.27 MB universal),
  **Android 7.0 (API 24)** and up.
* No Play Services, no analytics, no ads, **no INTERNET permission**: it cannot
  phone home because it cannot reach the network.
* The analysis features other apps put behind a subscription — GAP, zones,
  Relative Effort, Fitness & Freshness, load flags, race predictions, VDOT paces
  — implemented from published sports science, offline.
* **141 Rust tests** and **24 JUnit tests** that drive the same engine through
  the real JNI bridge, including end-to-end simulations of a real 1 Hz GPS run.
* **Week, month, year and all-time training log** with per-sport totals,
  elevation, calories, Relative Effort, streak, best week, a weekly goal,
  personal records, recent runs and per-kilometre splits.
* **Segments without a server:** a finished run's route becomes a segment, and
  every later run is matched against it for a time and a best. Drawn on the
  Fitness screen and checked on a real emulator screen in CI.
* **48 sport types** with the correct display for each (min/km, min/100 m,
  km/h), metric or imperial units, best efforts with cross-run PR deltas, power
  curve and FTP, MET calories, and a grade-adjusted average in every summary.
* **Works with no extra device.** With only a phone it estimates heart rate,
  zone and cadence from speed and grade (labelled `est`), and reports pace fade
  where a strap would report decoupling. A chest strap is optional: the app
  scans for one and uses it the moment it connects.

## Why this exists

`com.strava_492.11.xapk` was reviewed twice (see
[`docs/01-strava-492.11-analysis.md`](docs/01-strava-492.11-analysis.md), which
records the exact `aapt2` commands so every claim can be re-checked). Two
findings shaped the project:

1. Strava's live audio is **scripted to a workout step** (Runna-powered). It is
   good, and it is not a control loop: there is no cumulative time delta against
   a schedule, no anaerobic-reserve model, and the target never moves when the
   athlete's remaining capacity changes.
2. Its analytics are arithmetic, not data. GAP, Relative Effort, Fitness &
   Freshness, best efforts and race predictions are all reproducible from
   published formulas plus your own history. The paywall is a product decision.

Runmax keeps the useful parts, drops the 176 MB of maps/social/telemetry, and adds
the control layer.

## The coach

### The delta

Not "your pace is off right now" — that number swings ±10 s/km on consumer GPS.
The coach compares **time against the schedule at the same distance**:

| Situation | What you hear |
|---|---|
| On schedule | nothing |
| 14 s behind, 3 km to go | "You are 14 seconds down on 4:30 pace. You need 4:24 from here." |
| 8 s ahead | "You are 8 seconds up on 4:30 pace. Hold this." |
| Drifting | "You are losing 4 seconds per k per minute. Push now." |

### The six intensity zones

| Zone | Preset | Pace vs threshold | %HRmax | What the coach enforces |
|---|---|---|---|---|
| 1 | Recovery | 1.28–1.45 × | 62–72 | stay easy |
| 2 | Endurance | 1.16–1.30 × | 72–82 | **the ceiling most runners ignore** |
| 3 | Steady | 1.07–1.17 × | 82–87 | marathon-ish effort |
| 4 | Threshold | 0.98–1.08 × | 87–92 | aims at the *slow* end, deliberately |
| 5 | VO2max | 0.90–1.00 × | 92–97 | 3–5 min reps |
| 6 | Anaerobic | 0.80–0.92 × | 97+ | strides, hills, 800 m pace |

Plus **any custom band you type in** (pace and/or HR), and an RPE target (Borg
CR10) that is resolved to the pace band that effort costs *you*.

### Zone discipline

The most common real coaching intervention is not "go faster", it is "this is
supposed to be easy". Separate from the pace loop, because on a hill "on target
pace" and "in zone 2" are different questions:

> "You are above Z2 Endurance at 168 bpm. Ease back to hold the zone."
> "8 seconds per k inside Z2 Endurance. Slow down."

### Adaptive pacing

A finite anaerobic reserve **D′** is spent above critical speed and refills
exponentially below it (τ ≈ 119/190/336 s by recovery intensity). The target
moves within a bounded ±6 %:

* reserve < 20 % with > 1 km to go → ease up to 3 %;
* reserve > 60 % with < 600 m to go → a paid-for kick, up to 2 % faster;
* currently > 4 % slower than goal → concede up to 4 %.

Never more than 6 %: a coach that moves the target 20 % mid-run is flailing.

### Everything else the coach says

Splits with the delta · finish projections · hill mode (target switches to
grade-adjusted pace) · HR-zone breaches with lag-aware phrasing · early-pace
guard · fade detection · cadence relative to *your own* baseline (never "180") ·
workout countdowns and auto-advance · goal marks.

Presets: `minimal`, `standard`, `coach`, `chatty`. Targets: pace band, intensity
zone, HR zone, RPE, free run.

## Analysis (the paywalled tier, offline)

Grade Adjusted Pace (effort + Minetti models) · 5/6/7-zone HR models (LTHR,
%HRmax, custom) · pace zones anchored on threshold speed · Relative Effort ·
Fitness & Freshness (CTL/ATL/TSB) · best efforts with cross-run PR deltas ·
workout-step compliance · TRIMP and sRPE load · ACWR *shown as weak context* · session-spike flag (the 2025 BJSM rule, which outperforms ACWR) ·
monotony and strain · CTL ramp rate · aerobic decoupling (Pa:HR) · critical
speed and D′ from field efforts · Riegel and **VDOT** race equivalence · HRV
readiness (7-day lnRMSSD vs 60-day baseline).

## Workouts

`easy` · `long` · `tempo` · `threshold` · `intervals` (5 × 1 km) ·
`norwegian` (4 × 4 min, 3 min recovery) · `30_30` (12 × 30 s) · `cruise`
(5 × 1 mile at threshold) · `hills` · `fartlek` · `strides` · `freeform`.

Each shape exists because a study supports it — see
[`docs/03-coaching-science.md`](docs/03-coaching-science.md) and
[`docs/05-research-brief.md`](docs/05-research-brief.md), which also lists what
was **rejected** and why (no AI summaries, no single-night "recovery score", no
180 spm myth, no heat correction without a sensor).

## Devices and size

| Artefact | Size |
|---|---|
| Release APK, arm64-v8a | **517 KB** |
| Release APK, armeabi-v7a | 416 KB |
| Release APK, x86_64 | 584 KB |
| Release APK, universal (all 3 ABIs) | 1.34 MB |
| Debug APK, universal | 2.5 MB |
| Strava XAPK, for comparison | 176.4 MB |

`minSdk 24` (Android 7.0), `targetSdk 35`, arm64 + armv7 + x86_64. Permissions:
fine location, foreground service, notifications, activity recognition, vibrate,
wake lock, Bluetooth (for a chest strap). **No INTERNET.**

## Build

```bash
# 1. Engine tests — no Android toolchain required
cd core && cargo test

# 2. Kotlin + JNI tests — the same engine, built for this computer, called
#    through the real JNI bridge from JUnit. No phone, no emulator.
./gradlew testDebugUnitTest

# 3. Signed APK (needs JDK 17, Android SDK + NDK 27, Rust targets)
rustup target add aarch64-linux-android armv7-linux-androideabi x86_64-linux-android
echo "sdk.dir=$ANDROID_HOME" > local.properties
bash tools/make-keystore.sh          # once, kept outside the repo
set -a; . "$HOME/.runmax-signing/keystore.properties"; set +a
./gradlew assembleRelease
# app/build/outputs/apk/release/app-universal-release.apk
```

Release signing, the four GitHub secrets and the tag command are in
[`docs/11-release-signing.md`](docs/11-release-signing.md).

Install and on-phone checks: [`docs/08-install-and-codespaces.md`](docs/08-install-and-codespaces.md).
Using the app day to day: [`docs/10-how-to-use.md`](docs/10-how-to-use.md).
A dev container (`.devcontainer/`) gives the same build in GitHub Codespaces,
including `tools/dex/` for the APK analysis, so nothing has to be installed on
the workstation.

Gradle invokes cargo for all three ABIs and copies `librunmax.so` into `jniLibs`;
there is no manual step. Per-ABI splits are enabled, with a universal APK kept for
sideloading.

The unit tests use the `cargoHost` task: the same `runmax-jni` crate is built for
the host, and the test JVM loads it. That is how the recording path, the HUD
strings, the saved card, the GPX export and the heart-rate payload parsing are
checked without a device.

## Layout

```
core/runmax-engine/   pure Rust: filter, pace, zones, intensity, delta, coach,
                      workout, load, readiness, vdot, record, session,
                      sport, analysis (best efforts, power, calories)
core/runmax-jni/      JNI + C ABI bridge (4 entry points, one string protocol)
app/                  Kotlin shell: Activity, foreground service, TTS,
                      BLE heart rate, settings
docs/                 artefact review, feature parity, coaching science,
                      architecture, research brief, performance & RE notes
.devcontainer/        Codespaces machine + Android SDK/NDK setup
tools/dex/            dependency-free DEX string/class reader (Python)
```

## Status

**Download:** the signed APK is on the
[Releases page](https://github.com/rdxhemadri/Project-Runmax/releases/latest).
Take the `universal` file, open it on the phone and allow the install.

Working: recording with GNSS filtering and auto-pause, the full coach (delta,
six zones, adaptive target, zone discipline), 12 workouts, BLE heart-rate
pairing, GPX/CSV export, zone models, load/readiness maths, VDOT paces, best
efforts with PR deltas across runs, local segments, the week/month/year training
log, signed release APKs, crash recovery of an interrupted run, and the Android
build including R8 release shrinking.

Not yet: segment leaderboards (needs other athletes' data), photos and gear,
barometric altitude wiring, localisation of cue strings, Health Connect export.
See [`docs/09-roadmap.md`](docs/09-roadmap.md).

**Verified on an emulator, not on a phone.** Two GitHub Actions jobs run the real
APK on Android 7 (API 24) and Android 14 (API 34):

* *crash recovery* — start a run, `am force-stop`, reopen, the "Unfinished run"
dialog must be on screen, press "Save it", the journal must be gone;
* *fitness segments* — record a run, stop it, reopen, tap FITNESS, the SEGMENTS
heading and the "Save last route as a segment" button must be drawn, and the
saved route must appear in the list.

Both upload screenshots and `uiautomator` dumps as artifacts. Still unobserved:
TTS voice output and BLE strap pairing (no strap, no audio on a headless
emulator), and any physical phone. See
[`docs/04-architecture.md`](docs/04-architecture.md) and
[`docs/06-performance-and-re.md`](docs/06-performance-and-re.md).

## Contribute

This is a normal open-source project: issues, pull requests, MIT licence. Read
[`CONTRIBUTING.md`](CONTRIBUTING.md) for the build, the rules and a list of good
first issues. [`docs/09-roadmap.md`](docs/09-roadmap.md) is the open work and the
list of things that were decided against, with the reason.

The rules that keep it usable: Rust first, no copied code or assets, every
number from a published source, old phones stay supported.

```bash
cd core && cargo test            # engine
./gradlew testDebugUnitTest      # the same engine through JNI
./gradlew assembleDebug          # APK
```

Every pull request runs those two test commands (`.github/workflows/checks.yml`).
A push to `main` also runs both emulator checks. No phone is needed to work on
the project.

## Licence

MIT. No Strava code, assets, data or trademarks are used; feature behaviour was
implemented from public sports-science literature and open formats.

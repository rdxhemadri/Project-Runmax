# Contributing to Runmax

Runmax is a small, offline running app: a Rust engine and a thin Android shell.
This page tells you how to build it, test it and get a change merged. It is
written so a first-time contributor can do it without asking anyone.

## Ground rules

1. **Rust first.** Maths, recording, filtering and text belong in
   `core/runmax-engine`. Kotlin may only place views, talk to Android APIs and
   hold state on disk. If a change adds arithmetic to Kotlin, move it.
2. **No copying.** Do not paste Strava code, assets, strings, icons or data. Do
   not decompile an app and copy its implementation. Feature *behaviour* may be
   reimplemented, and every number must come from a published paper, a standard
   or an open format. Write the source in the code comment or in `docs/`.
3. **Stay small.** No new dependency without a reason in the pull request. The
   app has no network permission, no database and one screen; keep it that way.
   A feature that needs a server, an account or Play Services does not fit.
4. **No invented science.** A new "score" needs a paper. A guess must be labelled
   as a guess in the UI, as `est` does for heart rate and cadence.
5. **Old phones matter.** `minSdk 24` (Android 7.0) is a promise. Framework APIs
   above 24 need a `Build.VERSION.SDK_INT` check.

## Build and test

You need JDK 17, the Android SDK with NDK 27, and Rust. The dev container
(`.devcontainer/`) and GitHub Codespaces already have all of it; see
[`docs/08-install-and-codespaces.md`](docs/08-install-and-codespaces.md).

```bash
# 1. Engine only. No Android toolchain needed, and this is where most changes go.
cd core && cargo test

# 2. Real JNI calls from JUnit. Builds the same engine for your computer.
./gradlew testDebugUnitTest

# 3. The APK.
./gradlew assembleDebug
# app/build/outputs/apk/debug/app-universal-debug.apk
```

Emulator checks run on GitHub, not on your machine: push a branch and open a pull
request. `Checks` runs `cargo test` and `testDebugUnitTest` in about five
minutes. On `main`, the `Emulator crash recovery` workflow runs the app on
Android 7 and Android 14, drives a run, kills the app, and opens the Fitness
screen. Both upload screenshots and screen dumps as artifacts, so a failing run
shows you the phone screen without a phone.

## Where a change goes

| You want to change | File |
|---|---|
| GPS filtering, distance, pace, splits | `core/runmax-engine/src/filter.rs`, `record.rs` |
| Coach cues, delta, zones, adaptive target | `core/runmax-engine/src/coach.rs`, `delta.rs`, `intensity.rs` |
| Analysis: GAP, load, VDOT, best efforts, power | `core/runmax-engine/src/analysis.rs`, `vdot.rs`, `load.rs` |
| A new engine command | `core/runmax-engine/src/session.rs`, then `app/src/main/java/ai/runmax/core/Engine.kt` |
| A screen, a dialog, a button | `app/src/main/java/ai/runmax/MainActivity.kt` |
| Recording service, notification, sensors | `app/src/main/java/ai/runmax/RecordService.kt` |
| Settings and saved data | `app/src/main/java/ai/runmax/Prefs.kt` |

The bridge is one string protocol: `nativeCommand(handle, "verb key:value …")`
returns `verb|key=value;key=value` lines. A new command needs three things: the
Rust match arm, a Rust test, and, if the shell uses it, a JUnit test in
`app/src/test/java/ai/runmax/core/`.

## Tests

Every behaviour change needs a test that fails without it.

- Engine: a `#[cfg(test)]` module in the same file. Prefer a simulated 1 Hz GPS
  track over hand-written numbers.
- Bridge: `app/src/test/.../EngineHostTest.kt` drives the real library.
- Screen: only when the flow needs a real phone (dialogs, services, permissions).
  Say clearly in the pull request if you did not see the screen.

Run the smallest useful check. `cargo test` before `./gradlew`; one focused test
class while you iterate (`./gradlew testDebugUnitTest --tests '*SegmentHostTest'`).

## Good first issues

These are small, self-contained and each one is a real improvement:

1. **Weekly training log screen.** A seven-day table of distance, time and load
   under FITNESS. Data already exists: `Prefs.dailyLoads` and `record` history.
2. **Barometric altitude.** Use `Sensor.TYPE_PRESSURE` when present and fall back
   to GPS altitude. Changes the climb number, not the UI.
3. **Health Connect export.** Write exercise and distance after a save, behind an
   `SDK_INT` check, with no new dependency if possible.
4. **Localise the cues.** Cue strings are Rust `format!` calls. Add a phrase
   table with English first, then one more language.
5. **Release signing docs.** A short page on making your own keystore and a
   signed APK, so people can install their own build.
6. **More tests for `segment.rs`.** A loop route, a run that crosses itself, and a
   route recorded in the opposite direction.

Comment on the issue before you start, so two people do not build the same thing.

## Pull requests

- One change per pull request, with a title like `feat: weekly training log`.
- Say what a user notices, and which check you ran.
- Fill in the template. The copying checkbox is not a formality.
- Screenshots help for anything visual; screen dumps from the emulator workflow
  are fine.
- A change that makes the app bigger by more than about 50 KB needs a reason.
- Never commit `local.properties`, `*.apk`, `.toolchain/`, or a device address.

## Reporting a bug

Use the bug template. Give the phone model, the Android version, and what you
did. Remove your home address from any GPX file before you attach it.

## Licence

By contributing you agree that your work is released under the MIT licence in
[`LICENSE`](LICENSE).

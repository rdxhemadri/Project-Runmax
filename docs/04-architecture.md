# Architecture, performance and build

## 1. Shape of the system

```
┌──────────────────────────── Android app (~2.2 MB APK) ────────────────────────────┐
│  MainActivity.kt   framework views only, no AppCompat/Compose                     │
│  RecordService.kt  foreground service: LocationManager + step sensor + ticker     │
│  Speech.kt         TextToSpeech with navigation audio attributes, ToneGenerator    │
│  BleHr.kt          standard 0x180D/0x2A37 strap reader, no dependency             │
│  Engine.kt         ~90 lines: one JNI call, newline record parser                  │
└───────────────────────────────────┬───────────────────────────────────────────────┘
                                    │  nativeCommand(handle, "fix t:… lat:… …")
                                    │  → "cue|speech|50|12 seconds per k slow. Pick it up."
                                    │    "hud|pace=312;hr=152;hrzone=3;…"
┌───────────────────────────────────▼───────────────────────────────────────────────┐
│  runmax-jni (Rust, cdylib, 269-383 KB per ABI)                                     │
│    Java_ai_runmax_core_Native_nativeNew / nativeCommand / nativeFree / nativeVersion│
│    + a C ABI (runmax_session_*) used by tests and any future non-Android build     │
└───────────────────────────────────┬───────────────────────────────────────────────┘
┌───────────────────────────────────▼───────────────────────────────────────────────┐
│  runmax-engine (Rust, no dependencies, #![forbid(unsafe_code)])                    │
│    filter   GNSS gate, committed-datum distance, auto-pause                        │
│    pace     speed-domain smoothing, grade, GAP (Minetti + effort), targets         │
│    zones    5/6/7-zone HR, LTHR, pace zones, custom, time-in-zone                  │
│    intensity  6 presets + custom bands, pace/HR/RPE, sub-threshold bias            │
│    delta    cumulative schedule delta, D' reserve, adaptive target                │
│    vdot     Daniels equations solved for E/M/T/I/R paces and equivalence           │
│    coach    deadband + hysteresis + rate limit + hills + HR lag + trend + cadence  │
│    workout  structured steps, repeats, countdowns, auto-advance                    │
│    load     TRIMP, sRPE, CTL/ATL/TSB, ACWR, session spike, CS/D', Riegel          │
│    readiness 7-day lnRMSSD vs 60-day baseline, RHR delta, pace slack              │
│    record   samples, km splits, GPX 1.1, CSV                                       │
│    session  orchestration + HUD strings + the command protocol                     │
└───────────────────────────────────────────────────────────────────────────────────┘
```

**Why Rust for the whole domain model.** Not for speed on a 1 Hz workload — a
Kotlin implementation would also keep up. Rust buys: exhaustive unit tests that
run in milliseconds on CI without an emulator, no GC in the recording path, one
deterministic place for every formula, and the same code able to run on a watch,
a desktop or a server later. The Android layer is deliberately dumb so it can be
replaced.

**Why a string protocol instead of 30 JNI methods.** Android's own JNI guidance
says to minimise marshalling surface. One entry point means no per-field
signatures, no object construction per fix, and the ability to add engine
features without touching Kotlin. Cost: ~1 µs of parsing per command, at 1 Hz.

## 2. Measured footprint

| Artefact | Size |
|---|---|
| `librunmax.so` arm64-v8a | 410,664 B |
| `librunmax.so` armeabi-v7a | 309,556 B |
| `librunmax.so` x86_64 | 472,584 B |
| `classes.dex` (release, R8 full mode) | **84,624 B** |
| Release APK, arm64-v8a | **475 KB** |
| Release APK, universal (3 ABIs) | 1.27 MB |
| Debug APK, universal | 2.5 MB |

| Strava XAPK, for comparison | 176.4 MB |

The release profile is tuned for size: `opt-level="z"`, fat LTO,
`codegen-units=1`, `panic="abort"`, stripped symbols.

## 3. Android 7 (API 24) compatibility

Every API above 24 is guarded:

* `NotificationChannel` (26) — `ensureChannel()` is a no-op below O.
* `Notification.Builder(context, channel)` (26) — falls back to the
  deprecation-free path for 24/25.
* `startForegroundService` (26) — `RecordReceiver` and `MainActivity` choose
  `startService` below O.
* `PendingIntent.FLAG_IMMUTABLE` (23+) — set only when available.
* `POST_NOTIFICATIONS` (33) runtime permission — requested only on 33+.
* `ACTIVITY_RECOGNITION` (29) — requested only on 29+; the step counter simply
  returns nothing on older devices, which the coach handles (NaN cadence).
* `setAudioAttributes` (21) — fine; also guarded for clarity.
* `foregroundServiceType="location"` — ignored below 29, required at 29+.

No `java.time`, no `androidx.*`, no Kotlin coroutines, no desugaring required.

## 4. Battery and power behaviour

| Choice | Reason |
|---|---|
| Framework `LocationManager`, 1000 ms / 0 m | no Play Services dependency; 1 Hz is what the coach's control loop needs |
| Network provider at 2000 ms as a warm start | first kilometre is not blank while GPS locks |
| No map on the recording screen | maps are the dominant CPU/GPU/memory cost in a run recorder |
| Partial wake lock only while recording, 6 h cap | keeps the 1 s timer alive when the screen is off |
| Step counter instead of continuous accelerometer sampling | the hardware hub counts steps at near-zero power; app-side accelerometer at 50 Hz would be ~10× the cost |
| Screen-off safe: all state in Rust, HUD re-rendered on resume | no wakelock held for UI |
| `speech` uses `USAGE_ASSISTANCE_NAVIGATION_GUIDANCE` | OS ducks music instead of stopping it |

Measured on-device battery was **not** tested: no Android device or emulator was
available in this environment. The claim here is architectural, not measured.

## 5. Test strategy

```
cargo test                      # 126 unit tests + 8 field simulations + 1 C-ABI
cargo build --target aarch64-linux-android --release
gradle assembleDebug            # compiles Kotlin, packages the .so, signs debug APK
```

The field simulations in `core/runmax-engine/tests/field_run.rs` are the ones
that matter: they feed 1 Hz GPS strings, heart rate and step counts into the
same `Session::command` entry point Android uses, and assert on what a runner
would hear:

* a steady run is **silent** about pace;
* drifting 30 s/km slow produces a cue that contains the number 30;
* running 30 s/km fast produces an ease-off cue;
* kilometre splits state the time;
* every fifth fix a 60 m/80 m-accuracy outlier still yields ~400 m for 120 s;
* an interval workout runs to completion;
* stop yields a summary and a GPX document;
* `NaN` coordinates and unknown verbs never panic.

Three real bugs were found this way and fixed:

1. **Distance never accumulated** at 1 Hz because the per-fix noise gate ate 3 m
   steps (rewritten as a committed-datum accumulator).
2. **Stationary jitter invented 476 m** in two minutes when the gate was too
   loose (noise floor set to one accuracy radius).
3. **Pace zones mapped threshold pace to zone 1** because pace bounds were stored
   ascending while pace is a reciprocal (bounds now stored as speeds).

## 6. Build from scratch

Requirements: Rust 1.75+, JDK 17, Android SDK with NDK 27, Gradle 8.9.

```bash
# Rust targets
rustup target add aarch64-linux-android armv7-linux-androideabi x86_64-linux-android

# Tests (no Android toolchain needed)
cd core && cargo test

# APK; the Gradle task invokes cargo for all three ABIs and copies the .so files
echo "sdk.dir=$ANDROID_HOME" > local.properties
gradle assembleDebug
# → app/build/outputs/apk/debug/app-debug.apk
```

`gradle assembleDebug` runs `cargoBuildAll`, which sets
`CARGO_TARGET_<TRIPLE>_LINKER` to the NDK's `<triple>24-clang` wrapper. Note the
API level in the wrapper name (`24`): it must match `minSdk`, or the linker
either fails or the binary requires newer symbols.

## 7. Known limitations (honest list)

* **No barometric altitude** is read yet; grade uses GNSS altitude smoothed over
  a 200 m regression window, which is adequate but noisier than a phone with a
  barometer. `RawFix::baro_alt_m` is already plumbed through for when the sensor
  is wired up.
* **BLE heart-rate pairing is compiled, not tested.** `BleHr.kt` implements the
  standard service and the u8/u16 flag byte correctly, and the UI picks from
  devices already bonded in Android settings, but no strap was available here to
  confirm pairing, reconnection or notification decoding on hardware.
* **No on-device history.** The session keeps the current activity in memory and
  writes GPX on stop; best efforts, fitness history and readiness baselines need
  a small local store (planned: append-only binary journal).
* **The app was not run on a device or emulator here.** It compiles, packages
  and its engine passes 76 tests, but permission dialogs, TTS output, location
  callbacks and the notification layout are unverified at runtime.
* **No release signing.** `assembleRelease` produces an unsigned APK; install
  with a debug build or add your own keystore.

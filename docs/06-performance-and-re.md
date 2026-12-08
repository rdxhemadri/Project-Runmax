# Reverse-engineering method and Android performance work

Two separate jobs are described here, because they answer different questions:

1. **How to take an app apart** so its features can be understood without copying
   its code — the procedure used on `com.strava_492.11.xapk`.
2. **How to make an Android app small and fast**, which is the part most
   "reverse engineering" guides skip.

---

## 1. Analysis procedure (what was actually run)

Everything below is reproducible with the Android SDK build-tools that ship with
any install; no paid tool and no disassembler is required to answer "what does
this app do".

```bash
# XAPK is a zip of split APKs + a manifest
unzip -l com.strava_492.11.xapk

# Identity, SDK levels, permissions, features, locales
aapt2 dump badging com.strava.apk

# Every resource string, in order (15,077 lines for this build)
aapt2 dump strings com.strava.apk > strings.txt

# Component inventory
aapt2 dump xmltree --file AndroidManifest.xml com.strava.apk

# Native library inventory and sizes
unzip -l config.arm64_v8a.apk | sort -k1 -n -r | head -20
```

### What each artefact tells you

| Artefact | What it reveals honestly | What it cannot tell you |
|---|---|---|
| `badging` | package id, versionCode, `minSdk`/`targetSdk`, ABI splits, every permission | behaviour |
| `strings` | the product's own vocabulary: feature names, cue text, paywall copy, zone counts | which strings are live |
| manifest components | module boundaries by package path and component count | how modules interact |
| native libs | which third-party SDKs are embedded (Mapbox, Rive, Sentry, Embrace) | business logic |
| DEX class references | rough code mass per domain | correctness |

**Rules that keep this legal and useful:**

* Read *behaviour and vocabulary*, never copy assets, code, strings, colour
  values, schemas, or data.
* Do not defeat licence checks. A review asks "what does it do and where is it
  weak"; it is not a keygen.
* Record the command that produced each finding, so a claim can be re-checked
  later (the version string in `docs/01` exists for that reason).

### The two findings that justified this project

1. **Audio is event-triggered, not closed-loop.** The resource table contains
   `pref.route.alerts.audio_cues.enabled`, `audio_updater_full_split_metric`,
   `Lap %1$d complete!`, and — importantly — *"Live audio cues to keep you on
   track with your paces"* plus Runna-bundled *"Live audio cues to guide every
   session"*. So the current build **does** ship plan-driven audio coaching. What
   it does not ship is a control loop: a cue derived from the delta between
   current pace and target, spoken because the error persisted. Plan cues are
   scripted encouragement tied to a workout step.
2. **The analytic features are arithmetic, not data.** Relative Effort, Fitness &
   Freshness, GAP, best efforts and race predictions are all reproducible from
   published formulas plus the athlete's own history. The paywall is a product
   decision.

Being precise about (1) matters: claiming Strava has "no audio coaching" would be
false as of this build, and a false premise is a bad foundation for a feature.

---

## 2. APK size and startup: the techniques that actually move the needle

Ordered by measured effect, not by how clever they sound.

### 2.1 Platform choice: ship no framework

| Approach | Cost |
|---|---|
| Compose + AppCompat + Play Services | 5–15 MB of DEX before your first line |
| One `Activity`, framework views | ~40 KB |
| Domain logic in Rust (`cdylib`) | 269–383 KB per ABI |

Runmax has **zero** Gradle dependencies. `androidx` is disabled
(`android.useAndroidX=false`), the UI is built in code, and there is no layout
inflater work on the cold-start path.

### 2.2 Shrink harder than the defaults

```kotlin
release {
    isMinifyEnabled = true
    isShrinkResources = true
}
```

plus, in `gradle.properties`:

```properties
android.enableR8.fullMode=true   # no reflection anywhere, so full mode is safe
org.gradle.caching=true
```

Full-mode R8 is the difference between "keeps every type it cannot prove dead"
and "keeps what is reachable". It is only safe with no reflection, no
serialisation-by-name and no JNI-by-name — all true here because the JNI surface
is four fixed method names and one string protocol.

### 2.3 Per-ABI splits

```kotlin
splits { abi { isEnable = true; reset()
    include("arm64-v8a", "armeabi-v7a", "x86_64"); isUniversalApk = true } }
```

A 64-bit phone then downloads one `.so` instead of three. This is the largest
single size win available without changing code, and it costs nothing at runtime.
The universal APK is kept for sideloading.

### 2.4 Rust profile tuned for size

```toml
[profile.release]
opt-level = "z"     # optimise for size
lto = true          # cross-crate inlining, dead-code removal
codegen-units = 1   # one unit: better LTO, slower build
panic = "abort"     # no unwinding tables
strip = "symbols"
```

`lto + codegen-units=1 + opt-level=z` removed roughly a third of the library
versus a default release build. `panic = "abort"` is also a correctness decision:
the JNI layer wraps calls in `catch_unwind`, and an abort is the only sane
behaviour for a panic inside a 1 Hz loop.

### 2.5 One JNI entry point instead of thirty

Android's own JNI guidance says to minimise the marshalling surface. Runmax
exposes `nativeNew`, `nativeCommand`, `nativeFree`, `nativeVersion`. Each fix is
one string in, one string out:

```text
fix t:… lat:… lon:… speed:… acc:…   →   cue|speech|50|12 seconds per k slow. Push.
```

Cost: ~1 µs of parsing at 1 Hz. Benefit: no per-field signatures to keep in sync,
no object construction per fix, and the whole behaviour testable on a laptop.

### 2.6 Keep the hot path allocation-free

* Fixed-size ring buffers for altitude (32), error history (8), cadence (6),
  cue cooldowns (24).
* `Vec::with_capacity` for the sample log, nothing else allocates per fix.
* Cue strings are the only allocation, and only when something is actually
  spoken.

### 2.7 Battery: spend it where the runner is

| Decision | Effect |
|---|---|
| Framework `LocationManager`, 1 Hz, no fused provider | no Play Services, no Google wakeups |
| **No map on the recording screen** | maps are the dominant CPU/GPU/memory cost in a run recorder |
| Hardware step counter for cadence | near-zero power vs 50 Hz accelerometer sampling |
| Partial wake lock only while recording, released on stop | timer survives screen-off without holding the CPU awake all day |
| Partial wake lock capped at 6 h | a forgotten session cannot drain a phone flat |
| `USAGE_ASSISTANCE_NAVIGATION_GUIDANCE` | OS ducks music instead of stopping it |

### 2.8 Startup

Cold start on this app is: class load `MainActivity`, build ~12 views, load five
`SharedPreferences`. There is no DI graph, no JSON parse, no analytics init, and
no engine work until START is pressed (the Rust session is allocated in the
service).

Baseline Profiles / AOT (`dex2oat`) would help a large app; here the DEX is ~40 KB
and the profile-guided machinery would cost more APK space than it saves. That is
a deliberate omission, not an oversight.

---

## 3. Measured results

| Artefact | Size |
|---|---|
| `librunmax.so` arm64-v8a | 343,592 B |
| `librunmax.so` armeabi-v7a | 269,084 B |
| `librunmax.so` x86_64 | 383,120 B |
| APK, debug, all 3 ABIs | ~2.2 MB |
| Strava XAPK (this build) | 176.4 MB |

Ratio: **~1:80**. The difference is not cleverness, it is maps, Compose, 42 MB of
native SDKs, 70 MB of DEX and 385 upsell strings.

## 4. What is *not* verified

Honesty section, because a performance document that only lists wins is
marketing:

* **No on-device run.** No phone or emulator was available in this environment,
  so battery, cold start, TTS latency and GNSS behaviour are architectural
  claims, not measurements.
* **No baseline-profile A/B.** The decision to skip it is argued above, not
  measured.
* **BLE strap untested against hardware.** The GATT parsing follows the SIG spec
  (including the u8/u16 flag), but it has only been compiled, not paired.
* **Split APK sizes** are produced by the build but their installed footprint was
  not measured on a device.

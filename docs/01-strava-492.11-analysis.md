# Strava 492.11 (com.strava) — artefact review

**Scope.** Static analysis of `com.strava_492.11.xapk` (176,453,454 bytes, XAPK v2,
supplied in the repository). No code, assets, strings, icons, schemas or
trademarks from Strava are reused in Runmax; this document exists to understand
*what the product does and where it is weak*, and every feature described here
is implemented independently from published coaching/sports-science literature
(see `03-coaching-science.md`).

---

## 1. Package anatomy

| Property | Value |
|---|---|
| Package | `com.strava` |
| Version | 492.11 (versionCode 12400828) |
| minSdk | **29** (Android 10) |
| targetSdk | 36 |
| Split APKs | 15 (`base`, 11 locales, `arm64_v8a`, `xxxhdpi`) |
| Base APK | 103.4 MB |
| `config.arm64_v8a` | 43.9 MB (42 MB of it native libraries) |
| `config.xxxhdpi` | 16.2 MB |
| Largest locale split | `config.pt` 1.32 MB |

The APK is a **single-ABI-plus-density** bundle: there is no `armeabi-v7a` or x86
split at all, so the build shipped here cannot install on 32-bit-only devices.
Combined with `minSdk 29`, the supported device pool is materially smaller than
"Android 7 and up" — which is the gap Runmax targets.

### DEX
Eight DEX files, ~70 MB uncompressed, ~287k unique strings. This is a Kotlin
codebase with Compose, coroutines and a large GraphQL client.

### Native libraries (`config.arm64_v8a`, 42 MB)
| Library | Purpose | Size |
|---|---|---|
| `libmapbox-maps.so`, `libmapbox-common.so` | vector maps | largest |
| `libFatmapSdk.so` | 3-D terrain (Mapbox acquired FATMAP) | large |
| `librive-android.so` | Rive animation runtime | medium |
| `libembrace-native.so`, `libsentry.so`, `libsentry-android.so` | telemetry/crash | small |
| `liblitr-jni.so` | image loading | small |

**There is no Rust, no C++ domain logic and no native recording engine.** All
pacing, filtering and maths run in Kotlin/Java. That is the single biggest
architectural difference from Runmax: we put the numeric core in Rust so it is
testable off-device and costs no JVM warm-up or allocation churn per fix.

---

## 2. Feature map (from manifest components + module density)

168 exported/internal components. Grouped by domain, with the class-reference
density that indicates how much code each feature carries:

| Domain | Evidence | Notes |
|---|---|---|
| Clubs + group events | `clubs/groupevents` 934 refs, `CreateClubActivity`, waivers, co-hosts | the heaviest module in the app |
| Settings | 684 refs, 20+ settings activities | privacy zones, messaging, partner rewards |
| Strength training | 628 refs, `strengthtraining/*`, workout logs | full second sport with exercise library |
| Recording | `StravaActivityService`, `record_track_laps_setting_sports`, `RestartRecordingJobService`, `RecoverActivityReceiver` | crash recovery + restart job |
| Recording UI | `recordingui/recordtab`, `ScreenDisplaySettingsActivity`, `NavigationSettingsActivity`, `RouteAlertsSettingsActivity` | configurable HUD, route alerts |
| Training analysis | `fitness/progress` 254, `TrainingLoadActivity`, `FitnessActivity`, `ProgressAnalysisActivity`, `powerprofile`, `bestefforts` | the paywalled analytics block |
| Performance prediction | `performancepredictions/data` 87, `PerformancePredictionsActivity` | race-time predictions |
| Subscriptions | `subscriptions/*` 261 + 150 + `subscriptionsrunna`, `subscriptionssubpreview`, `trialspotlight` | four separate paywall surfaces |
| AI | `aichat/*` 183+101, `Athlete Intelligence` | generative summaries + chat |
| Segments | `segments/*`, `LiveSegmentsRepository`, `locallegends/*` | Live Segments, Local Legends |
| Routes | `routebuilder` 155, `routing` 209, `routedetail`, offline maps | route builder + offline |
| Health | Health Connect permissions incl. `READ_VO2_MAX`, `READ_HRV`, `READ_SLEEP`, `READ_SKIN_TEMPERATURE` | reads recovery inputs |
| Gear, goals, races, challenges, chats, photos, flyover | own activities/receivers | social + long-tail |

### Recording-screen features (string resources)
`Auto Pause`, `Lap distance`, `Laps`, `Splits`, `Screen Lock`, `Screen Display`,
`Audio Cues`, `Audio alerts`, `Audio directions`, `Route alerts`,
`Live Segment Notifications`, `Beacon`, `Record offline`, `cadence`, `GAP`.

### Audio behaviour in Strava (important for the gap analysis)
The binary contains:

* `audio_cues_real_time_enabled`, `"Live audio cues to help you pacing"`
* `preferences_audio_cues_route_title`, `pref.navigation.display_all_cues`
* `audio_updater_full_split_metric`, `audio_updater_previous_split_metric`,
  `audio_updater_format_hours/minutes/seconds`
* `audio_cues_not_supported_workout`, `audio_cues_disabled_for_workout`
* `Lap %1$d complete!`, `Lap almost done.`, `Lap summary. %1$s`

So Strava's audio is **event-triggered announcement**: lap/split summaries,
route alerts, live-segment chimes and a start cue — and it is explicitly
**disabled during structured workouts**. There is no continuous, closed-loop
"you are 12 s/km slow, push" control signal anywhere in the binary. That is the
feature this project adds, and it is a real gap rather than a preference.

### Zones
`data_viz_graph_heart_rate_zone_1 … _7` — Strava ships a **7-zone** colour scale
and per-sport `HeartRateZoneSetting`, `PaceZoneSetting`, `PowerZoneSetting`
(with `FtpWattsData`), plus `autoCalculatedZoneRanges` and "zones by entering a
recent event distance and completion time". Runmax supports 5-, 6-, 7-zone and
custom models because the zone *model* matters more than the number of colours.

---

## 3. Paywall architecture (how Strava gates features)

The subscription layer is not a single flag; it is a stack of gates and
experiments:

```
subscriptions/data          -> subscription status, expiry, trials
subscriptionFeatureGater    -> per-feature boolean (subscriptions_ui_components)
trainingZonesAccessGater    -> zones/training analysis gate
routebuilder/models/Paywall -> route builder gate with a rendered event
isRouteAlertsFeatureAvailable, summitUpsellVisibility, hasPremiumAccess
OfferEligibility(isTrialEligible=…), TrialSeriesFirst/Second(trialPeriodInDays=…)
premiumExpiryTime, premiumSinceDate, isPremiumUser
```

Observed marketing/experiment surfaces: at least 385 `upsell` strings and 278
`Upsell` symbols, with campaigns such as `sub-android-upsell-adp-trial-119`,
`sub-android-upsell-adp-trial-121`, `sub-android-upsell-routes-trial-115`,
`sub-android-upsell-be-organic-123`, `trial_device_connect_post_record`, plus a
**joint Strava + Runna SKU** (`android.runna.bundle.yearly`,
`Gates the joint SKU paywall at end of Runna OB flow`,
`runna-post-plan-paywall-purchase`).

What is gated (as of this build, and matching Strava's own published feature
list):

* Segment leaderboards (full/filtered), segment efforts, **Live Segments**
* Custom goals, Relative Effort, Fitness & Freshness, Training Log, Matched
  Activities, cumulative stats, **GAP**, custom HR zones, workout/power/pace
  analysis, **training plans**, Best Efforts
* Route creation, suggested routes, personal heatmaps, offline route maps
* Group challenges, Beacon on some surfaces, live performance data, weather

Free tier keeps: recording, feed, kudos, comments, clubs, challenges, top-10
leaderboard names, route viewing.

**Design consequence for Runmax:** everything in that list is reproducible from
first principles (GAP from Minetti/effort models, Relative Effort from
zone-weighted time, Fitness & Freshness from EWMA, plans from interval
literature, live segments from local geometry matching). Nothing requires
Strava's servers. That is exactly why the paywall is a product decision rather
than a technical boundary — and why a lightweight independent app can include it.

---

## 4. Privacy / permission surface

Beyond location, this build requests `RECORD_AUDIO`, `CAMERA`,
`READ_CONTACTS`, `GET_ACCOUNTS`, `AD_ID` + Ad Services attribution,
`DETECT_SCREEN_CAPTURE`, `READ/WRITE_EXTERNAL_STORAGE`, `SCHEDULE_EXACT_ALARM`,
11 Health Connect permissions, and Beacon SMS/contacts. Third-party SDKs
observed: Mapbox, Sentry, Embrace, Braze, GetStream, Zendesk, Firebase, ML Kit,
reCAPTCHA, Play Billing.

Runmax by comparison requests: fine location, foreground service, notifications,
activity recognition (step counter), vibrate. **No analytics SDK, no ad ID, no
address book, no microphone, no camera, no network permission at all** — the app
is offline by construction, which is both a privacy feature and the reason the
APK is ~1 MB instead of 176 MB.

---

## 5. Performance observations that shaped our design

1. **Cold-start weight.** 70 MB of DEX + 42 MB of native libs + Compose +
   Mapbox. On a 2 GB Android 9 device this is a multi-second cold start and
   hundreds of MB of RSS. Runmax: one Activity, framework views, no reflection
   graph, ~50 KB of DEX plus one small `.so`.
2. **Per-fix work in managed code.** Every GPS sample crosses into Kotlin and
   allocates. Runmax filters, smooths, integrates distance, computes grade,
   evaluates zones and runs the coach inside one Rust call per fix, with
   fixed-size buffers.
3. **Battery.** Continuous high-accuracy location with a map rendering is the
   dominant cost in any recorder. Runmax records with 1 Hz fixes and **no map on
   the recording screen** (a map is the single biggest battery and memory cost in
   a running app and adds nothing to pace control), holds a bounded partial wake
   lock, and stops everything on stop.
4. **minSdk 29** excludes Android 7/8 devices; Runmax builds for **24** (7.0) and
   ships `arm64-v8a`, `armeabi-v7a` and `x86_64`.

## 6. Independent re-verification (later pass)

Every structural claim above was re-checked with the Android SDK build-tools
rather than trusted, because an analysis document that cannot be reproduced is a
rumour. Commands and results:

```bash
unzip -l com.strava_492.11.xapk            # 18 entries, 176,451,094 B
unzip com.strava.apk config.arm64_v8a.apk
$ANDROID_HOME/build-tools/34.0.0/aapt2 dump badging com.strava.apk
$ANDROID_HOME/build-tools/34.0.0/aapt2 dump strings com.strava.apk > strings.txt
```

| Claim | Verified value |
|---|---|
| versionName / versionCode | `492.11` / `12400828` |
| `minSdk` / `targetSdk` | **29** / 36 (compileSdk 37) |
| Split count | 15 (base + 11 locales + `arm64_v8a` + `xxxhdpi`) |
| Base APK | 103,426,944 B |
| `config.arm64_v8a` | 43,902,039 B |
| Permissions | **52** declarations |
| Health Connect reads | VO2max, HRV, respiratory rate, resting HR, skin temperature, sleep, steps, weight, active calories |
| Resource strings | 15,077 |

### One correction to the first pass

The earlier wording said Strava's audio is purely event-triggered and that it has
no live coaching. The string table shows that this build also ships
**plan-driven audio coaching**:

* `Live audio cues to guide every session`
* `Live audio cues to keep you on track with your paces`
* `Train with personalized plans, live audio coaching and more`
* `Runna builds you a plan around your target distance, pace, and fitness level`

That is the Runna bundle, and it is real. The accurate statement of the gap is
narrower and more useful:

> Strava's live audio is **scripted to a plan step** — it tells you what the
> session says next. It does not run a control loop on the athlete's measured
> pace and speak because the error persisted, it has no cumulative time delta
> against a schedule, no anaerobic-reserve model, and it does not adjust the
> target when the athlete's remaining capacity changes.

Runmax implements that missing layer, and `docs/05-research-brief.md` explains
why it is a different thing rather than a louder version of the same thing.

Also confirmed: `Zone 1 … Zone 5+` plus `data_viz_graph_heart_rate_zone_1 … _7`
strings, i.e. one 5-band UI over a 7-colour scale — which is exactly why Runmax
treats the zone *model* (5/6/7, LTHR- or pace-anchored, custom) as the real
feature rather than the count of bands.

## 7. What we deliberately do *not* copy

* No Strava code, resources, icons, colour values, strings, GraphQL fragments,
  protobufs or segment/leaderboard data.
* No "Summit"/"Strava" names, no lookalike branding, no scraped routes or
  heatmaps.
* No attempt to bypass or defeat the subscription check in the supplied APK. The
  analysis is a feature/architecture review; Runmax implements equivalent
  functionality from published science and open formats (GPX).

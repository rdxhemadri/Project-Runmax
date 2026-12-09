# What is actually inside com.strava 492.11, and what we did with it

This is the evidence log for the second, deeper pass over the supplied
`com.strava_492.11.xapk`. Every claim below comes from a command that was run on
this machine, in this repository, and can be re-run. Nothing here is copied
into Runmax: the APK is read to learn *what the product does*, and Runmax
implements the same capability from published formulas and its own code.

## 1. Method (tools that were available)

`jadx` was not installed and could not be downloaded in this environment, so the
analysis used two things that were available:

1. `unzip` + the Android SDK `aapt2`/`dexdump` from build-tools 34.0.0.
2. A small DEX reader written for this job (`/tmp/dexstrings.py`,
   `/tmp/dexdump2.py`, not committed): it parses the DEX header, string table,
   type/proto/field/method ids, `class_def_item` list and `class_data_item`
   method list, then decodes the common Dalvik opcodes to recover the string
   constants and call targets of each method.

That is the same information jadx starts from (it adds a Java-like renderer).
It is enough to prove which features exist, which are remote, and which are
computed on the device.

Commands:

```bash
unzip -o com.strava_492.11.xapk -d /tmp/xapk
unzip -o /tmp/xapk/com.strava.apk -d /tmp/xapk/main
python3 /tmp/dexstrings.py classes*.dex        # 8 DEX -> 471,244 strings
python3 /tmp/dexdump2.py classes7.dex DataPeekFeature   # per-method strings/calls
aapt2 dump badging com.strava.apk
```

## 2. What the strings and classes showed

### 2.1 The app is not obfuscated at package level

Real names survive R8:

```
Lcom/strava/subscriptions/ui/datapeek/DataPeekFeature$BestEfforts
Lcom/strava/subscriptions/ui/datapeek/DataPeekFeature$HeartRateZones
Lcom/strava/subscriptions/ui/datapeek/DataPeekFeature$PowerSkills
Lcom/strava/subscriptions/ui/datapeek/DataPeekFeature$RacePredictions
Lcom/strava/subscriptions/ui/datapeek/DataPeekFeature$TrainingLog
Lcom/strava/subscriptions/ui/datapeek/DataPeekFeature$WorkoutAnalysis
Lcom/strava/bestefforts/data/BestEffortSportType
Lcom/strava/powerprofile/data/PowerLevelConstants
Lcom/strava/activitydetail/power/ui/ActivityPowerCurveActivity
Lcom/strava/fitness/gateway/FitnessApi
Lcom/strava/trainingload/data/models/TrainingLoadStatus
```

`DataPeekFeature` is the paywall's own enum: it is the list of features the app
shows behind the subscription, and it names them exactly. That is the most
useful single artefact in the APK for a parity checklist.

### 2.2 Where the maths actually runs

The interesting part: the paywalled analytics are **server features**. There is
no `SufferScore` class, no `RelativeEffortCalculator`, no GAP function in the
DEX. The client has:

* `FitnessApi`, `FitnessResponse`, `FitnessProfile` - it *fetches* fitness.
* `BestEffortsApi`, `BestEffortsGraphQLDataSource` - it *fetches* best efforts.
* `PowerCurveApi`, `PowerResponse`, `AthletePowerProfileData` - it *fetches*
  the curve and the classification.
* `TrainingLoadActivity`, `TrainingLoadStatus` - it *fetches* load.

So "unlock the paid features by patching the APK" is not a code change: the
numbers are not in the binary. That is why Runmax computes them locally instead,
and why this pass focused on *reproducing the definitions* rather than reading
someone else's implementation.

What the client does own:

| Client-side logic | Evidence |
|---|---|
| Auto-pause | `auto_pause_start` / `auto_pause_end`, `auto_pause_run`, `auto_pause_ride` |
| GAP as a display option | `AVG_PACE_GRADE_ADJUSTED`, `GRADE_ADJUSTED_DISTANCE` |
| Audio cue scheduling | `audio_cues_distance`, `audio_cues_live_segments`, `audio_cues_stop_start` |
| Live segment approach/complete | `live_segment_approach`, `live_segment_completed_audio` |
| Screen/HUD configuration | `record_track_laps_setting_sports`, `ScreenDisplaySettingsActivity` |
| Sport key vocabulary | enum values `TrailRun`, `EBikeRide`, `VirtualRun`, `Handcycle`, `BackcountrySki`, `HighIntensityIntervalTraining`, `Snowboard` |
| Best-effort distances | `400m`-class marks plus `1k`, `5k`, `10k`, `Marathon` |
| Zone vocabulary | `data_viz_graph_heart_rate_zone_1 … _7`, `FtpWattsData`, `autoCalculatedZoneRanges` |
| Workout file format | `assets/sample_workout.json`: `sections` -> `exerciseGroups` -> `exercises` -> `sets` with `valueType: REPETITIONS`, `min`/`max` |

### 2.3 Health and permission surface (unchanged conclusion)

52 permission declarations, including Health Connect reads of VO2max, HRV,
respiratory rate, resting HR, skin temperature, sleep, steps and weight. Runmax
still asks for none of that: it uses the phone's own sensors and published
physiology.

## 3. What was built in this pass

All of it runs with only a phone. No account, no network, no strap.

1. **Every sport type, in one table** (`core/runmax-engine/src/sport.rs`).
   48 sports, each with the right display metric (min/km, min/100 m, km/h, or
   nothing), whether GAP applies, whether power applies, whether cadence
   applies, and a MET value for calories. Aliases resolve (`mtb`, `pool`,
   `treadmill`, `gym`, ...).
2. **Unit handling for what the app displays** (`units.rs`). Pace per km or per
   mile, speed in km/h or mph, swim pace per 100 m or 100 yd, distance in km or
   mi, elevation in m or ft. The engine sends ready-formatted strings (`pstr`,
   `dstr`, `astr`, `gstr`), so the Kotlin shell has no unit logic to disagree
   with it.
3. **Best efforts** (`analysis.rs`). Standard marks per sport family, computed
   by interpolated sliding window over the recorded track: 400 m to marathon,
   1 km to 100 miles for riding, 100 m to 2.4 miles for swimming.
4. **Power curve and FTP** (`analysis.rs`). 5 s to 60 min best average power,
   from a running model (Minetti cost x speed x mass x 31 % efficiency) or the
   road-load equation for cycling. The 1 s mark is reported as zero because a
   model cannot resolve one second. FTP is 95 % of the best 20 min. Labelled
   `est` everywhere.
5. **Power zones** (`zones.rs`). Coggan's 55/75/90/105/120 % FTP bands as a
   fifth zone preset, so power sessions are coached like pace sessions.
6. **MET calories** (`record.rs`). ACSM `MET x 3.5 x kg / 200 x minutes`,
   scaled by observed heart rate when a strap is present. Replaces the old
   "1 kcal per kg per km" rule, which was wrong for every sport except running.
7. **Average GAP** in the summary and the saved card (`avg_gap_s_per_km`).
8. **UI**: sport and unit fields in setup, sport-aware HUD, best efforts, GAP
   and estimated FTP on the saved card and in the Fitness screen.

## 4. The subscription checklist, and where each item now runs

Strava's own help centre lists what a subscription buys: segment leaderboards
and Live Segments, custom goals, Relative Effort, Fitness & Freshness, training
log, power curve, Training Zones, performance predictions, routes and safety
features (Strava Help Center, "What Features Are Included in a Strava
Subscription", 2026; "Performance Predictions"; "Training Zones on Strava").
The APK's `DataPeekFeature` enum is the same list in code form. This is the
mapping:

| Paywalled feature | Where it lives in Strava | Runmax |
|---|---|---|
| Best efforts and PRs | server (`BestEffortsApi`) | local `analysis::best_efforts`; PR delta across runs stored per sport |
| Heart-rate zones | server (`autoCalculatedZoneRanges`) | local `zones.rs`, five presets plus custom |
| Power skills / power curve / FTP | server (`PowerCurveApi`) | local model, `analysis::power_curve`, `ftp_from_curve` |
| Race predictions | server ML model | local VDOT + Riegel + critical speed, `vdot.rs`, `load.rs` |
| Training log | server | local daily load log, `report hist:`, Fitness screen |
| Workout analysis | server | local per-step target vs actual, `analysis::workout_compliance`, shown on the saved card |
| Relative Effort | server | local zone-weighted score, `load::relative_effort` |
| Fitness & Freshness | server | local CTL/ATL/TSB, `FitnessModel` |
| Segment leaderboards, Live Segments, Local Legends | server + other athletes | not reproduced: needs a network and a population |
| Routes, community routes, heatmaps | server + aggregate data | not reproduced |
| Beacon / safety broadcast | server | not reproduced: live sharing needs a backend |

So six of the six `DataPeekFeature` items have a local implementation. The
remaining rows are data products, not formulas: no amount of reverse
engineering of the client produces other athletes' times.

## 5. Review pass: what was cut

The second read removed code that was written but never called, so the shipped
binary is smaller and there is one implementation of each idea:

* `sport::records_track` - never called; the recorder always keeps samples.
* `analysis::zone_time` - duplicated the incremental accumulation in
  `Session`, which is the one the HUD and summary use.
* `Session::hud_lines` - the Kotlin HUD reads the protocol fields (`pstr`,
  `dstr`, ...); the second formatting path could drift from the first.
* `preset_zone_summary` - unused helper for a settings screen that never
  shipped.
* `units::fmt_weight`, `units::fmt_temp` - no weight or temperature is shown
  anywhere; body mass stays a plain number in setup.
* The 1 s power entry is no longer a modelled number that looks real; it is
  reported as zero, and the saved `peak` is the maximum of the curve instead of
  the first entry (which had become zero).
* **Bug fix found by the review:** a distance-based workout step was fed the
  running total distance instead of the distance since the last fix, so every
  `1 km rep` completed on its first sample. The player now gets the delta, and
  a session test runs a full warm-up plus rep to prove it.

The saved card now also takes its distance and average pace strings from Rust
(`dstr`, `astr`), so an imperial session cannot show a metric card.

## 6. Honest limits

* No device or emulator is available here, so the new UI paths are compiled and
  unit-tested but not viewed on a screen.
* The running-power model is a model. It is useful for pacing and for trend,
  and it is not a substitute for a power meter.
* Cycling power needs mass and assumes a road position (CdA 0.32 m²,
  Crr 0.005); a mountain-bike position will read low.
* Strava's exact server constants for Relative Effort remain unknown; Runmax
  uses its own zone-weighted effort score, which is documented as such.

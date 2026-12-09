# Install the app, and develop it in Codespaces

## 1. Which APK to install

Build outputs (one per ABI, plus a universal one):

```
app/build/outputs/apk/release/app-arm64-v8a-release-unsigned.apk
app/build/outputs/apk/release/app-armeabi-v7a-release-unsigned.apk
app/build/outputs/apk/release/app-x86_64-release-unsigned.apk
app/build/outputs/apk/release/app-universal-release-unsigned.apk
```

Most phones made since 2017 are `arm64-v8a`. Use the universal APK if you are
not sure. The per-ABI file is about 0.47 MB; the universal one is 1.27 MB.

The release APKs are **unsigned**. Android refuses an unsigned release build,
so install the debug build, or sign the release build first:

```bash
# debug build: already signed with the debug key
./gradlew assembleDebug
adb install -r app/build/outputs/apk/debug/app-universal-debug.apk
```

To sign a release build with your own key (one time):

```bash
keytool -genkeypair -keystore runmax.jks -alias runmax -keyalg RSA \
        -keysize 2048 -validity 10000
apksigner sign --ks runmax.jks \
        --out runmax-arm64.apk \
        app/build/outputs/apk/release/app-arm64-v8a-release-unsigned.apk
adb install -r runmax-arm64.apk
```

Without a cable: copy the APK to the phone, open it in the file manager, and
allow "install unknown apps" for that file manager. Android 7 and newer all
work (`minSdk 24`).

## 2. What to check on the phone

Do this in order. Each line is one thing that the build here could not test.

1. **First launch** – the setup screen opens without a crash. Location and
   activity-recognition permissions are asked once.
2. **Setup fields** – set sport `Ride`, units `mi`, and save. Start a short
   recording. The pace line must show `km/h` (or `mph` in imperial), not
   `min/km`. Change back to `Run` and check `min/km` returns.
3. **Recording** – the timer, distance and pace move. Pause and resume; the
   timer stops and continues. The notification stays while recording.
4. **Voice** – a cue is spoken at the start and at each kilometre (or mile).
   Set verbosity to `minimal` and check the chatter stops.
5. **Heart rate** – with no strap the HR line shows a value with `est`. With a
   strap, pair it in the BLE picker and check `est` disappears.
6. **Stop** – the saved card shows distance, time, average pace in the chosen
   unit, kcal, GAP, and a `BEST` line with 1 km / 1 mile times. On a second
   run that is faster, a `PR -N s` line appears.
7. **Fitness screen** – opens, shows CTL/ATL/ACWR from saved runs, the last
   run's best efforts, and an estimated FTP when one exists.
8. **Sport check** – record a short `Swim` (pace per 100 m) and a
   `WeightTraining` session (no pace line, calories from MET).
9. **GPX** – after a run, the file appears under
   `Android/data/ai.runmax/files/activities/` and opens in another app.

If a step fails, note the sport, the unit setting, and the text on screen. That
is enough to reproduce it in a test.

## 3. Develop in Codespaces

The repository contains a dev container:

```
.devcontainer/devcontainer.json   machine, tools, extensions
.devcontainer/setup.sh            Android SDK, NDK, Rust targets, local.properties
tools/dex/                        the DEX reader used for the APK analysis
```

Open the repo on GitHub, press **Code → Codespaces → Create codespace on main**.
The first start runs `setup.sh` (about 2–4 GB of downloads, 5–10 minutes). After
that:

```bash
cd core && cargo test          # 135 tests, no Android tools needed
./gradlew assembleDebug        # builds Rust for 3 ABIs and the APK
```

The container uses the 4-core / 32 GB machine type. A 2-core machine can build
`core` but the Gradle + NDK build is slow.

### What is needed from you

I cannot create the Codespace for you, because it lives in your GitHub account.
I need:

1. **The repository on GitHub.** A remote for this folder, or the URL of an
   existing empty repo. `git remote -v` shows nothing today.
2. **A push.** The current work is uncommitted, so the container would start
   from the old tree. Say the word and I will commit and push.
3. **Codespaces enabled** for the account, with permission to create a
   codespace on that repo. The free monthly quota (120 core-hours on the free
   plan) is enough for review and test work.

Nothing needs to be installed on this machine. The container installs its own
JDK 17, Android SDK 35, NDK 27.0.12077973 and the three Rust Android targets.
Your APK signing key must **not** go in the repo; keep it local or in a Codespaces
secret.

### Reverse engineering in the container

`setup.sh` installs `unzip`, `python3` and (optionally) `jadx`. The scripts in
`tools/dex/` need only Python:

```bash
unzip -o com.strava_492.11.xapk -d /tmp/xapk
python3 tools/dex/dexstrings.py /tmp/xapk/main/classes*.dex
python3 tools/dex/dexdump2.py /tmp/xapk/main/classes7.dex DataPeekFeature
```

Do not commit the Strava APK or any extracted file. The analysis in
[`07-strava-apk-reverse-engineering.md`](07-strava-apk-reverse-engineering.md)
records the commands, not the artefacts.

## 4. Limits

No device or emulator is attached to this machine, so the UI paths in section 2
are compiled and unit-tested but not seen on a screen. The Codespace has the
same limit unless the phone is connected over `adb connect` (wireless debugging)
or an emulator is added to the container.

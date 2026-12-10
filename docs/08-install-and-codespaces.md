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

### Start the codespace

1. Sign in to GitHub as `rdxhemadri`.
2. Open `https://github.com/rdxhemadri/Project-Runmax`.
3. Check that the file list shows `.devcontainer/`. That proves the push worked.
4. Click the green **Code** button, then the **Codespaces** tab.
5. Click **Create codespace on main**.
6. Wait. The banner goes from *Setting up container* to *Running post-create
   command*. The first start downloads about 3–4 GB and takes 5–10 minutes.
7. Stop at the prompt if GitHub asks for a payment method. Codespaces needs a
   billing method on the account, even on the free plan.

The machine is 2 cores, 8 GB RAM, 32 GB disk. That is the default and the
cheapest type.

### Run the two checks

In the Codespaces terminal:

```bash
cd /workspaces/Project-Runmax
cd core && cargo test                 # expect: 135 passed
cd .. && ./gradlew testDebugUnitTest  # expect: BUILD SUCCESSFUL, 13 tests
./gradlew assembleDebug               # expect: BUILD SUCCESSFUL
ls -l app/build/outputs/apk/debug/app-universal-debug.apk
```

The second command builds `librunmax.so` for the codespace machine (the
`cargoHost` task) and loads it from JUnit, so the Kotlin shell, the JNI bridge
and the engine are tested together with no phone. The third command builds
`librunmax.so` for three ABIs with the NDK, then packages the APK.

Expected time for the first start: 5–10 minutes, most of it the NDK download
(about 2 GB). A later start reuses the cached container and is fast.

### When one check fails

Copy the last 50 lines of the terminal text and send them here. Send these
files with it if you can: `.devcontainer/setup.sh`, the start of the build log
(the lines about `sdkmanager`).

### Stop and delete the codespace

1. Open `https://github.com/codespaces`.
2. Click **Stop** on the codespace to stop the clock.
3. Click **Delete** when you no longer need it. The free plan has 120 core-hours
   and 15 GB-month of storage; a stopped codespace still uses storage.

### Options

- **A patch without a codespace.** The Rust tests need no Android tools, so
  `cd core && cargo test` works on any machine with Rust 1.75 or newer.
- **Wireless phone.** `adb connect <phone-ip>:5555` from the codespace does not
  work, because the phone is not on the same network. Use a local build for
  that.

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

The dev container has not been started on GitHub yet. This machine has no Docker
daemon, and the GitHub token here cannot create a Codespace (HTTP 403,
"Resource not accessible by personal access token"). So the container build is
not seen here. The first real start is yours.

What was checked here instead:

- `setup.sh` ran end to end from an empty SDK folder. It installed
  `platform-tools`, `platforms;android-35`, `build-tools;34.0.0`,
  `ndk;27.0.12077973` and the three Rust targets, wrote `local.properties`, and
exited 0. Only `apt-get` and `sudo` were stubbed, because this machine has no
  root.
- With that SDK, `cd core && cargo test` gave 135 passed and
  `./gradlew clean assembleDebug` gave BUILD SUCCESSFUL (41 tasks, all
  executed), with JDK 17, build-tools 34.0.0, NDK 27.0.12077973 and four debug
  APKs.
- The codespace itself was then started by you and built the APK in 1 m 47 s
  (40 tasks executed). `lintDebug` reports 0 errors and 34 warnings, and
  `testDebugUnitTest` runs 13 tests.
- jadx is optional and its GitHub download is now limited to 150 s. If it is
  slow, setup prints `jadx download failed` and still finishes. The build does
  not need jadx; only `tools/dex/dexdump2.py` benefits from it.

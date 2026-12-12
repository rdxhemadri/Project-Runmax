# Release signing and download

The goal: one signed APK, installed by anyone in one click from the Releases
page, with the keystore never in the repository.

## What is in the repo

| File | Job |
|---|---|
| `app/build.gradle.kts` | reads `RUNMAX_KEYSTORE` and signs the release build when the file exists |
| `.github/workflows/release.yml` | builds signed APKs on a `v*` tag and attaches them to a GitHub Release |
| `tools/make-keystore.sh` | makes the key outside the repo and prints the base64 for the secret |
| `.gitignore` | blocks `*.jks`, `*.keystore` and `keystore.properties` |

Nothing secret is committed: without a key the release build stays unsigned.

## One-time: make your key

```bash
bash tools/make-keystore.sh
```

It writes `~/.runmax-signing/runmax-release.jks` and
`~/.runmax-signing/keystore.properties` (mode 600), and prints the next steps.
Back both files up: the same key must sign every update, or Android refuses to
install over the old app.

## Build a signed APK on your computer

```bash
set -a; . "$HOME/.runmax-signing/keystore.properties"; set +a
./gradlew assembleRelease
ls app/build/outputs/apk/release/
```

Expected files:

* `app-universal-release.apk` — every CPU, the one to give people;
* `app-arm64-v8a-release.apk` — most phones;
* `app-armeabi-v7a-release.apk` — old 32-bit phones;
* `app-x86_64-release.apk` — emulators.

Check the signature:

```bash
$ANDROID_HOME/build-tools/35.0.0/apksigner verify --print-certs \
  app/build/outputs/apk/release/app-universal-release.apk
```

## Put the key in GitHub for tag builds

GitHub → repository → **Settings → Secrets and variables → Actions → New
repository secret**:

| Secret | Value |
|---|---|
| `ANDROID_KEYSTORE_BASE64` | `base64 -w0 ~/.runmax-signing/runmax-release.jks` |
| `ANDROID_KEYSTORE_PASSWORD` | from `keystore.properties` |
| `ANDROID_KEY_ALIAS` | `runmax` |
| `ANDROID_KEY_PASSWORD` | from `keystore.properties` |

## Make a release

```bash
git tag v0.4.0
git push origin v0.4.0
```

The `Release APK` workflow builds, checks the signature with `apksigner`, makes
the release (or adds the files to an existing one) and uploads:

* `Runmax-0.4.0-universal.apk`
* `Runmax-0.4.0-arm64.apk`
* `Runmax-0.4.0-armv7.apk`
* `Runmax-0.4.0-x86_64.apk`

The release page then has one download button per file, and each file is also
kept as a workflow artifact for 90 days.

Without the four secrets the workflow still builds, but with a throwaway key
and a warning in the release notes. That APK installs, but the next release
cannot update it: the user must uninstall the old app first. Add the secrets
before you give the link to other people.

## Install on a phone

1. Open the release page on the phone and download the **universal** APK.
2. Open the download. Android asks to allow installs from this app (Chrome or
   Files): allow it.
3. Play Protect may offer to scan the file: choose **Install anyway**.
4. Open Runmax, allow location, and press START.

Android 7.0 (API 24) and newer. No account and no network permission.

## Troubleshooting

* **`App not installed`** — an older Runmax with a different key is present.
  Uninstall it, or rebuild with the key that signed it.
* **`Keystore file not set`** — `RUNMAX_KEYSTORE` is empty or the path is wrong.
* **Gradle cannot find the key in CI** — check the secret name spelling and run
  the workflow again; a failed base64 decode stops in the "Signing key" step.

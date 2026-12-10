#!/usr/bin/env bash
# One-time setup for the Runmax dev container.
#
# Installs the Android SDK/NDK that Gradle needs, the Rust targets for all three
# packaged ABIs, and the small tools used for the APK analysis. Idempotent: it
# skips work that is already done, so a rebuilt container starts quickly.
set -euo pipefail

SDK="${ANDROID_HOME:-/usr/local/lib/android/sdk}"
CMDLINE_VERSION="11076708"
BUILD_TOOLS="34.0.0"
PLATFORM="android-35"
NDK="27.0.12077973"
TARGETS=(aarch64-linux-android armv7-linux-androideabi x86_64-linux-android)

echo "== Runmax setup =="
sudo apt-get update -qq
sudo apt-get install -y -qq unzip zip python3 curl git >/dev/null

# --- Android command-line tools -------------------------------------------
if [ ! -x "$SDK/cmdline-tools/latest/bin/sdkmanager" ]; then
  echo "Installing Android command-line tools into $SDK"
  sudo mkdir -p "$SDK/cmdline-tools"
  tmp="$(mktemp -d)"
  curl -fsSL --retry 3 --connect-timeout 20 -o "$tmp/tools.zip" \
    "https://dl.google.com/android/repository/commandlinetools-linux-${CMDLINE_VERSION}_latest.zip"
  unzip -q "$tmp/tools.zip" -d "$tmp"
  sudo mv "$tmp/cmdline-tools" "$SDK/cmdline-tools/latest"
  rm -rf "$tmp"
fi

# sdkmanager writes into $SDK as this user. Without this, the sudo mkdir above
# leaves the tree owned by root and every install fails with "permission denied".
sudo chown -R "$(id -u):$(id -g)" "$SDK"

export PATH="$SDK/cmdline-tools/latest/bin:$SDK/platform-tools:$PATH"
yes | sdkmanager --licenses >/dev/null || true
sdkmanager --install \
  "platform-tools" \
  "platforms;${PLATFORM}" \
  "build-tools;${BUILD_TOOLS}" \
  "ndk;${NDK}" >/dev/null

# Gradle reads this file; it is ignored by git.
echo "sdk.dir=$SDK" > local.properties

# --- Rust Android targets -------------------------------------------------
# The rust feature installs these too (targets option in devcontainer.json).
# This is the fallback for a container built with an older config.
for target in "${TARGETS[@]}"; do
  rustup target add "$target"
done

# --- Optional: jadx for Java-level decompilation --------------------------
# Last, and bounded: a slow GitHub download must never hold the setup open.
# The Rust/Gradle checks do not need jadx.
if ! command -v jadx >/dev/null 2>&1; then
  echo "Installing jadx (optional, for DEX -> Java)"
  JADX_VERSION="1.5.1"
  tmp="$(mktemp -d)"
  if curl -fsSL --retry 0 --connect-timeout 10 --max-time 150 -o "$tmp/jadx.zip" \
      "https://github.com/skylot/jadx/releases/download/v${JADX_VERSION}/jadx-${JADX_VERSION}.zip"; then
    sudo unzip -q "$tmp/jadx.zip" -d /opt/jadx
    sudo ln -sf /opt/jadx/bin/jadx /usr/local/bin/jadx
  else
    echo "jadx download failed; tools/dex/ still works with Python only"
  fi
  rm -rf "$tmp"
fi

echo
echo "Done."
echo "  cd core && cargo test"
echo "  ./gradlew assembleDebug"
echo "APK: app/build/outputs/apk/debug/app-universal-debug.apk"

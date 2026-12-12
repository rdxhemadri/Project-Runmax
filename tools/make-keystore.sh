#!/usr/bin/env bash
# Create the Runmax release signing keystore, outside the repository.
#
#   bash tools/make-keystore.sh
#
# The key lives in ~/.runmax-signing by default. Losing it means you cannot
# ship an update that installs over an older Runmax, so back it up somewhere
# safe. The script prints the base64 value for the GitHub secret.
set -euo pipefail

OUT="${1:-$HOME/.runmax-signing}"
KEYSTORE="$OUT/runmax-release.jks"
KEYTOOL="${JAVA_HOME:+$JAVA_HOME/bin/}keytool"
if ! command -v "$KEYTOOL" >/dev/null 2>&1; then
    echo "keytool not found. Install a JDK 17, or set JAVA_HOME first." >&2
    exit 1
fi
ALIAS="${RUNMAX_KEY_ALIAS:-runmax}"

if [ -f "$KEYSTORE" ]; then
    echo "Keystore already exists: $KEYSTORE"
    echo "Refusing to overwrite it: that would break updates."
    exit 0
fi

mkdir -p "$OUT"
chmod 700 "$OUT"

PW="${RUNMAX_KEYSTORE_PASSWORD:-$(head -c 48 /dev/urandom | base64 | tr -dc 'A-Za-z0-9' | head -c 32)}"

"$KEYTOOL" -genkeypair -v -keystore "$KEYSTORE" -alias "$ALIAS" \
    -keyalg RSA -keysize 4096 -validity 10000 \
    -storepass "$PW" -keypass "$PW" \
    -dname "CN=Runmax, O=Runmax, C=IN"

cat > "$OUT/keystore.properties" <<EOF
RUNMAX_KEYSTORE=$KEYSTORE
RUNMAX_KEYSTORE_PASSWORD=$PW
RUNMAX_KEY_ALIAS=$ALIAS
RUNMAX_KEY_PASSWORD=$PW
EOF
chmod 600 "$KEYSTORE" "$OUT/keystore.properties"

cat <<EOF

Keystore:  $KEYSTORE
Alias:     $ALIAS
Passwords: $OUT/keystore.properties   (mode 600)

Build a signed APK on this computer:

  set -a; . "$OUT/keystore.properties"; set +a
  ./gradlew assembleRelease
  # app/build/outputs/apk/release/app-universal-release.apk

Add the same key to GitHub so a tag builds the release:

  base64 -w0 "$KEYSTORE" | pbcopy   # or: | xclip -selection clipboard
  # GitHub -> Settings -> Secrets and variables -> Actions -> New secret
  #   ANDROID_KEYSTORE_BASE64    <- the base64 text
  #   ANDROID_KEYSTORE_PASSWORD  <- value from keystore.properties
  #   ANDROID_KEY_ALIAS          <- $ALIAS
  #   ANDROID_KEY_PASSWORD       <- value from keystore.properties

Then push a tag (for example v0.4.0) and the APKs appear in Releases.
EOF

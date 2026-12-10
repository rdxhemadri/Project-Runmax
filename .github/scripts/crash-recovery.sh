#!/usr/bin/env bash
# Crash-recovery check on a running emulator.
#
# Steps, in the order the phone would see them:
#   1. start a real run through the real service (instrumentation test),
#   2. feed GPS fixes so the journal reaches the disk,
#   3. `am force-stop` the app: this is the crash,
#   4. start the app again and assert the "Unfinished run" dialog is on screen,
#   5. press "Save it" and assert the journal is deleted (the run was saved).
#
# Every screen dump, screenshot and the logcat go to $OUT_DIR for the artifact.
set -euo pipefail

PKG=ai.runmax
OUT=${OUT_DIR:-out}
mkdir -p "$OUT"

fail() { echo "FAIL: $*" >&2; exit 1; }
step() { echo; echo "===== $* ====="; }

dump() { # $1 = local file to write the screen XML into
  local i
  for i in 1 2 3 4 5; do
    adb shell uiautomator dump /sdcard/ui.xml >/dev/null 2>&1 || true
    if adb shell cat /sdcard/ui.xml >"$1" 2>/dev/null && grep -q '<hierarchy' "$1"; then
      return 0
    fi
    sleep 2
  done
  fail "could not read the screen into $1"
}

echo "emulator: $(adb shell getprop ro.build.version.release | tr -d '\r') \
(API $(adb shell getprop ro.build.version.sdk | tr -d '\r'))"

step "install the app and the test APK"
# -g grants every runtime permission at install time. Without it, Android 12+
# puts a Bluetooth dialog over the app and hides the recovery dialog.
adb install -r -t -g app/build/outputs/apk/debug/app-universal-debug.apk
adb install -r -t -g app/build/outputs/apk/androidTest/debug/app-debug-androidTest.apk
adb shell pm list packages | grep -q "^package:$PKG$" || fail "$PKG is not installed"

step "grant the permissions the run path needs"
adb shell pm grant "$PKG" android.permission.ACCESS_FINE_LOCATION
adb shell pm grant "$PKG" android.permission.ACCESS_COARSE_LOCATION
# Older systems do not know these two and print a page of usage; silence it.
adb shell pm grant "$PKG" android.permission.ACTIVITY_RECOGNITION >/dev/null 2>&1 || true
adb shell pm grant "$PKG" android.permission.POST_NOTIFICATIONS >/dev/null 2>&1 || true
adb shell pm grant "$PKG" android.permission.BLUETOOTH_SCAN >/dev/null 2>&1 || true
adb shell pm grant "$PKG" android.permission.BLUETOOTH_CONNECT >/dev/null 2>&1 || true

# MainActivity first: it initialises Prefs, and it keeps the app in the
# foreground so the service may start without the Android 12+ restriction.
step "open the app once"
adb shell am start -W -n "$PKG/.MainActivity" >/dev/null
sleep 3

step "1. start a run"
adb logcat -c
adb shell am instrument -w -e class ai.runmax.CrashRecoveryStartTest \
  "$PKG.test/androidx.test.runner.AndroidJUnitRunner" | tee "$OUT/instrument.txt"
grep -q 'OK (1 test)' "$OUT/instrument.txt" || fail "the start test did not pass"

step "2. turn location on and feed GPS fixes"
# A fresh emulator image has location switched off, and a disabled provider
# sends no fixes at all. API 24 uses location_providers_allowed, newer ones
# location_mode; set both, then ignore whichever the image does not know.
adb shell settings put secure location_providers_allowed +gps,+network >/dev/null 2>&1 || true
adb shell settings put secure location_mode 3 >/dev/null 2>&1 || true

journal_bytes() {
  adb shell run-as "$PKG" wc -c files/run.journal 2>/dev/null | tr -d '\r' | awk '{print $1}'
}

BYTES=$(journal_bytes)
for round in 1 2 3; do
  echo "round $round: run.journal ${BYTES:-0} bytes"
  [ "${BYTES:-0}" -gt 0 ] && break
  for i in $(seq 1 8); do
    adb emu geo fix "13.4$round$i" "52.5$round$i" >/dev/null 2>&1 || true
    sleep 1
  done
  sleep 2
  BYTES=$(journal_bytes)
done
[ "${BYTES:-0}" -gt 0 ] || {
  adb logcat -d >"$OUT/logcat.txt" 2>&1 || true
  fail "run.journal is empty; nothing would be recovered"
}
echo "run.journal: $BYTES bytes"

step "3. force-stop mid-run (the crash)"
adb shell am force-stop "$PKG"
sleep 2
if adb shell dumpsys activity services "$PKG" | grep -q RecordService; then
  fail "RecordService survived the force-stop"
fi

step "4. open the app again and look for the dialog"
adb shell am start -W -n "$PKG/.MainActivity" >/dev/null
sleep 5
adb exec-out screencap -p >"$OUT/recovered.png" || true
dump "$OUT/recovered.xml"

# A system permission dialog sits in its own window above the app and hides
# the recovery dialog. Grant it and look again.
if grep -q 'permissioncontroller' "$OUT/recovered.xml"; then
  echo "a system permission dialog is covering the app; tapping ALLOW"
  read -r ALLOW_X ALLOW_Y < <(python3 - "$OUT/recovered.xml" <<'PY'
import re, sys
xml = open(sys.argv[1]).read()
m = re.search(r'(?i)<node[^>]*text="allow"[^>]*bounds="\[(\d+),(\d+)\]\[(\d+),(\d+)\]"', xml)
if m:
    print((int(m.group(1)) + int(m.group(3))) // 2, (int(m.group(2)) + int(m.group(4))) // 2)
PY
)
  if [ -n "${ALLOW_X:-}" ]; then adb shell input tap "$ALLOW_X" "$ALLOW_Y"; sleep 3; fi
  dump "$OUT/recovered.xml"
fi
# The framework theme upper-cases dialog buttons on older systems, so match
# the text without caring about case.
grep -qi 'Unfinished run' "$OUT/recovered.xml" \
  || fail 'the "Unfinished run" dialog was not on screen'
grep -qi 'save it' "$OUT/recovered.xml" || fail 'the dialog has no "Save it" button'
grep -qi 'discard' "$OUT/recovered.xml" || fail 'the dialog has no "Discard" button'
echo 'dialog found: "Unfinished run" with "Save it" and "Discard"'

step "5. press Save it and check the journal is gone"
read -r TAP_X TAP_Y < <(python3 - "$OUT/recovered.xml" <<'PY'
import re, sys
xml = open(sys.argv[1]).read()
for m in re.finditer(r'(?i)<node[^>]*text="save it"[^>]*bounds="\[(\d+),(\d+)\]\[(\d+),(\d+)\]"', xml):
    print((int(m.group(1)) + int(m.group(3))) // 2, (int(m.group(2)) + int(m.group(4))) // 2)
    break
PY
)
[ -n "${TAP_X:-}" ] || fail "could not find the coordinates of Save it"
echo "tapping Save it at $TAP_X,$TAP_Y"
adb shell input tap "$TAP_X" "$TAP_Y"
sleep 8

dump "$OUT/after-save.xml"
adb exec-out screencap -p >"$OUT/after-save.png" || true
if grep -qi 'Unfinished run' "$OUT/after-save.xml"; then
  fail "the dialog is still on screen after Save it"
fi
if adb shell run-as "$PKG" ls files/run.journal >/dev/null 2>&1; then
  fail "run.journal still exists after Save it"
fi
echo "journal deleted: the recovered run reached the normal save path"

step "what the recovery did"
adb shell run-as "$PKG" ls -l files/ || true
adb shell run-as "$PKG" ls -l /sdcard/Android/data/"$PKG"/files/activities/ 2>/dev/null || true
adb logcat -d >"$OUT/logcat.txt" 2>&1 || true
grep -E 'RunmaxService|Runmax' "$OUT/logcat.txt" | tail -40 || true

echo
echo "PASS: start, force-stop, reopen, dialog, save"

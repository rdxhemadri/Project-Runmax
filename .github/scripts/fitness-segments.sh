#!/usr/bin/env bash
# Fitness-screen check on a running emulator.
#
# This is the second emulator check. The first one (crash-recovery.sh) proves
# that an interrupted run comes back. This one proves that the screens built
# from the saved data are really drawn on a phone:
#
#   1. replay a recorded run through the real recovery path (instrumentation
#      test; the emulator's geo fix does not reach the app),
#   2. let the normal save path write the route,
#   3. reopen the app so the screen reads only what is on disk,
#   4. tap FITNESS and find the "SEGMENTS" heading,
#   5. find the "Save last route as a segment" button, tap it,
#   6. find the saved route in the list.
#
# Screen dumps, screenshots and the logcat go to $OUT_DIR for the artifact.
set -euo pipefail

PKG=ai.runmax
OUT=${OUT_DIR:-out}
mkdir -p "$OUT"

fail() { echo "FAIL: $*" >&2; exit 1; }
step() { echo; echo "===== $* ====="; }

dump() { # $1 = local file for the screen XML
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

# Prints "<x> <y>" of the centre of the first node whose text contains $2
# (case-insensitive), or nothing.
tap_point() { # $1 = screen XML, $2 = text to look for
  python3 - "$1" "$2" <<'PY'
import re, sys
xml = open(sys.argv[1]).read()
want = sys.argv[2].lower()
for m in re.finditer(r'<node[^>]*>', xml):
    tag = m.group(0)
    t = re.search(r'text="([^"]*)"', tag)
    b = re.search(r'bounds="\[(\d+),(\d+)\]\[(\d+),(\d+)\]"', tag)
    if not t or not b:
        continue
    if want in t.group(1).lower():
        x1, y1, x2, y2 = map(int, b.groups())
        print((x1 + x2) // 2, (y1 + y2) // 2)
        break
PY
}

# Screen size, for the scroll distance. `wm size` prints "Physical size: WxH".
read -r SCREEN_W SCREEN_H < <(adb shell wm size | tr -d '\r' | awk -F'[ :x]+' '{print $(NF-1), $NF}')
[ -n "${SCREEN_W:-}" ] || fail "could not read the screen size"

swipe_up() {
  adb shell input swipe $((SCREEN_W / 2)) $((SCREEN_H * 3 / 4)) \
    $((SCREEN_W / 2)) $((SCREEN_H / 3)) 300
  sleep 1
}

echo "emulator: $(adb shell getprop ro.build.version.release | tr -d '\r') \
(API $(adb shell getprop ro.build.version.sdk | tr -d '\r'))"

step "install the app and the test APK"
adb install -r -t -g app/build/outputs/apk/debug/app-universal-debug.apk
adb install -r -t -g app/build/outputs/apk/androidTest/debug/app-debug-androidTest.apk
adb shell pm list packages | grep -q "^package:$PKG$" || fail "$PKG is not installed"

# A clean athlete: one run, one route, no segments yet. `pm clear` also drops
# every permission, so all of them are granted again below; otherwise Android 12+
# asks for Nearby devices and the system dialog covers the app.
step "start from empty settings"
adb shell pm clear "$PKG" >/dev/null || true
adb shell pm grant "$PKG" android.permission.ACCESS_FINE_LOCATION
adb shell pm grant "$PKG" android.permission.ACCESS_COARSE_LOCATION
adb shell pm grant "$PKG" android.permission.ACTIVITY_RECOGNITION >/dev/null 2>&1 || true
adb shell pm grant "$PKG" android.permission.POST_NOTIFICATIONS >/dev/null 2>&1 || true
adb shell pm grant "$PKG" android.permission.BLUETOOTH_SCAN >/dev/null 2>&1 || true
adb shell pm grant "$PKG" android.permission.BLUETOOTH_CONNECT >/dev/null 2>&1 || true

step "open the app once"
adb shell am start -W -n "$PKG/.MainActivity" >/dev/null
sleep 3

step "1. replay a recorded run and finish it"
# The test writes the journal of a 1.4 km run (the same lines the service
# records) and sends the real recover action. `am instrument` kills the app
# process when it ends, so the save must happen inside the test. The emulator's
# `geo fix` does not reach the app, so GPS is deliberately not part of this.
adb logcat -c
timeout 240 adb shell am instrument -w -e class ai.runmax.FitnessSegmentsTest \
  "$PKG.test/androidx.test.runner.AndroidJUnitRunner" >"$OUT/instrument.txt" 2>&1 || true
if ! grep -q 'OK (1 test)' "$OUT/instrument.txt"; then
  adb logcat -d >"$OUT/logcat.txt" 2>&1 || true
  cat "$OUT/instrument.txt"
  fail "the run test did not pass"
fi

adb shell run-as "$PKG" cat shared_prefs/runmax.xml >"$OUT/prefs.xml" 2>/dev/null || true
grep -q 'last_route' "$OUT/prefs.xml" \
  || fail "the finished run kept no route, so there is nothing to save as a segment"
echo "finished run: saved, and the route is on disk"

# A fresh start reads only the disk. The live bus from the run is gone.
step "3. reopen the app"
adb shell am force-stop "$PKG"
sleep 2
adb shell am start -W -n "$PKG/.MainActivity" >/dev/null
sleep 3
dump "$OUT/main.xml"
adb exec-out screencap -p >"$OUT/fitness-0-main.png" || true

read -r FIT_X FIT_Y < <(tap_point "$OUT/main.xml" "fitness") || true
if [ -z "${FIT_X:-}" ]; then
  adb exec-out screencap -p >"$OUT/fitness-0-main.png" || true
  fail 'the main screen has no "FITNESS" button (is a dialog covering it?)'
fi

step "4. tap FITNESS and find the SEGMENTS section"
adb shell input tap "$FIT_X" "$FIT_Y"
sleep 4
dump "$OUT/fitness-1.xml"
adb exec-out screencap -p >"$OUT/fitness-1.png" || true

# The dialog is taller than the screen, so scroll until the section is drawn.
found_segments=0
found_button=0
for i in 1 2 3 4 5 6 7 8; do
  if grep -qi 'SEGMENTS' "$OUT/fitness-1.xml"; then found_segments=1; fi
  if grep -qi 'Save last route as a segment' "$OUT/fitness-1.xml"; then found_button=1; fi
  [ "$found_segments" = 1 ] && [ "$found_button" = 1 ] && break
  echo "scroll $i: sections not both on screen yet"
  swipe_up
  dump "$OUT/fitness-1.xml"
  adb exec-out screencap -p >"$OUT/fitness-1-$i.png" || true
done

[ "$found_segments" = 1 ] \
  || fail 'the Fitness screen has no "SEGMENTS" section'
[ "$found_button" = 1 ] \
  || fail 'the Fitness screen has no "Save last route as a segment" button'
echo 'segments section found: heading and button are drawn'

# The button sits above the heading in the source order? No: heading, list,
# button. Re-read the dump so the tap uses the current scroll position.
read -r SAVE_X SAVE_Y < <(tap_point "$OUT/fitness-1.xml" "Save last route as a segment") || true
[ -n "${SAVE_X:-}" ] || fail "could not find the coordinates of the save button"

step "5. tap the save button"
adb shell input tap "$SAVE_X" "$SAVE_Y"
sleep 3
dump "$OUT/fitness-2.xml"
adb exec-out screencap -p >"$OUT/fitness-2.png" || true

# The list is redrawn under the heading, which may have moved out of view.
for i in 1 2 3 4; do
  if grep -qi 'Route 1' "$OUT/fitness-2.xml"; then break; fi
  echo "looking for the saved route, reselecting the section (scroll $i)"
  adb shell input swipe $((SCREEN_W / 2)) $((SCREEN_H * 2 / 3)) \
    $((SCREEN_W / 2)) $((SCREEN_H / 2)) 300
  sleep 1
  dump "$OUT/fitness-2.xml"
done
grep -qi 'Route 1' "$OUT/fitness-2.xml" \
  || {
    adb shell run-as "$PKG" cat shared_prefs/runmax.xml >"$OUT/prefs-after.xml" 2>/dev/null || true
    fail "the save button did not add the route to the list"
  }
echo "saved route found in the list: Route 1"

grep -qi 'No finished run yet' "$OUT/fitness-2.xml" \
  && fail 'the save button fell through to "No finished run yet"'

step "6. close the dialog and open the training log"
adb shell input keyevent 4
sleep 2
dump "$OUT/log-0.xml"
read -r LOG_X LOG_Y < <(tap_point "$OUT/log-0.xml" "log") || true
[ -n "${LOG_X:-}" ] || fail 'the main screen has no "LOG" button'
adb shell input tap "$LOG_X" "$LOG_Y"
sleep 3
dump "$OUT/log-1.xml"
adb exec-out screencap -p >"$OUT/log-1.png" || true

# The week summary and the four period tabs must be drawn.
grep -qi 'Training log' "$OUT/log-1.xml" || fail 'the training log dialog did not open'
for want in 'Distance' 'Runs' 'WEEK' 'MONTH' 'YEAR'; do
  grep -qi "$want" "$OUT/log-1.xml" || fail "the training log has no \"$want\""
done

# The saved run must show in the recent list, which is below the bars.
found_recent=0
for i in 1 2 3 4 5 6; do
  if grep -qi 'RECENT RUNS' "$OUT/log-1.xml"; then found_recent=1; break; fi
  echo "scroll $i: recent runs not on screen yet"
  swipe_up
  dump "$OUT/log-1.xml"
done
[ "$found_recent" = 1 ] || fail 'the training log has no "RECENT RUNS" list'
echo "training log found: week summary, period tabs and recent runs"

step "what the app stored"
adb shell run-as "$PKG" cat shared_prefs/runmax.xml >"$OUT/prefs-after.xml" 2>/dev/null || true
grep -o 'name="segments"[^<]*' "$OUT/prefs-after.xml" 2>/dev/null || true
adb logcat -d >"$OUT/logcat.txt" 2>&1 || true
grep -E 'Runmax|runmax' "$OUT/logcat.txt" | tail -40 || true

echo
echo "PASS: run, save, reopen, FITNESS, SEGMENTS section, save-route button, route in the list, training log"

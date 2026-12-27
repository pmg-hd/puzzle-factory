#!/bin/sh
# Does with the running game what players do: leaves for another app, comes back, changes system settings and closes it.
# Fails if the game restarts, crashes or stops drawing. Run it after tools/test_android.sh.
# Everything waits for what the game writes to the log: an emulator without a graphics card needs a second or more for every frame.
set -u
app=com.puzzlefactory.game
failed=0
pid() { adb shell pidof "$app" | tr -d '\r'; }
open() { adb shell am start -n "$app/.MainActivity" >/dev/null; }
fail() {
    echo "lifecycle: FAILED: $1"
    # What the game was doing, once: the stacks need a root shell, which the emulator has.
    if [ "$failed" = 0 ]; then
        adb logcat -d | grep -E " (SDL|SDL/APP|AndroidRuntime|libc|DEBUG|ActivityManager) *:|vulkan|Surface.*puzzle" | tail -60
        adb root >/dev/null 2>&1; sleep 3; adb wait-for-device
        adb shell "debuggerd -b $(adb shell pidof $app | tr -d '\r')" | grep -A 22 -E '"(SDLThread|.*puzzlefactory.*|SDL.*)"' | head -90
    fi
    failed=$((failed + 1))
    if [ "$failed" -ge 3 ]; then
        echo "lifecycle: giving up"
        adb logcat -d > lifecycle.txt
        exit 1
    fi
}

# wait_for SECONDS COMMAND: until the command succeeds. Fails after that time.
wait_for() {
    end=$(($(date +%s) + $1)); shift
    until "$@"; do
        [ "$(date +%s)" -lt "$end" ] || return 1
        sleep 2
    done
}
gone() { [ -z "$(pid)" ]; }
# The process that runs now has drawn 20 frames.
playing() { now=$(pid); [ -n "$now" ] && adb logcat -d --pid="$now" -s SDL/APP | grep -q "frames in"; }
# How often the game was left, and whether it has drawn again since the last time.
times_left() { adb logcat -d -s SDL/APP | grep -c "left after"; }
returned() {
    [ "$(pid)" = "$before" ] || return 0
    [ "$(times_left)" -gt "$left" ] && adb logcat -d -s SDL/APP | grep -E "left after|back after" | tail -1 | grep -q "back after"
}

# leave COMMAND: leaves the game and waits until it has noticed. An emulator that needs seconds for a frame may not get to that before
# the game is opened again, and then nothing was tested. A command that got lost is repeated; if the game never notices, `check` fails.
noticed() { gone || [ "$(times_left)" -gt "$left" ]; }
leave() {
    for _ in 1 2 3; do
        "$@" >/dev/null
        wait_for 40 noticed && return
    done
}

# The title screen always moves: two pictures of a game that draws are never the same.
drawing() {
    sleep "$1"
    adb exec-out screencap -p > first.png
    for _ in $(seq 20); do
        sleep 3
        adb exec-out screencap -p > second.png
        cmp -s first.png second.png || return 0
    done
    return 1
}

# start_again: opens the game when it is not running.
start_again() {
    open
    wait_for 240 playing || fail "$1: the game does not start again"
}

# check NAME: the same process still runs and draws again.
check() {
    wait_for 180 returned; in_time=$?
    now=$(pid)
    if [ -z "$now" ]; then fail "$1: the game closed"; start_again "$1"
    elif [ "$now" != "$before" ]; then fail "$1: the game restarted"; start_again "$1"
    elif [ "$in_time" != 0 ]; then fail "$1: no new frames"
    elif drawing 3; then echo "lifecycle: ok: $1"
    else fail "$1: the screen stands still"; fi
    left=$(times_left)
    before=$(pid)
}

adb shell am clear-exit-info "$app" >/dev/null 2>&1
before=$(pid)
left=$(times_left)

leave adb shell input keyevent KEYCODE_HOME; sleep 2; open; check "home and back"
leave adb shell am start -a android.settings.SETTINGS; sleep 2; open; check "another app and back"
adb shell cmd statusbar expand-notifications; sleep 4; adb shell cmd statusbar collapse
# The game stays open behind the notifications: it only has to go on.
if [ "$(pid)" = "$before" ] && drawing 10; then echo "lifecycle: ok: notifications"; else fail "notifications"; fi
leave adb shell input keyevent KEYCODE_SLEEP; sleep 2; adb shell input keyevent KEYCODE_WAKEUP; adb shell wm dismiss-keyguard; check "screen off and on"

leave adb shell input keyevent KEYCODE_HOME; sleep 2
adb shell cmd uimode night yes; adb shell settings put system font_scale 1.15; adb shell wm density 400
sleep 3; open; check "system settings changed meanwhile"
adb shell wm density reset

# Android ends waiting apps when it needs their memory. The game then has to start as if nothing had happened.
ended() { adb shell am kill "$app"; sleep 1; gone; }
adb shell input keyevent KEYCODE_HOME; sleep 6
if wait_for 60 ended; then
    open
    if wait_for 240 playing && drawing 3; then echo "lifecycle: ok: ended while waiting"; else fail "ended while waiting: does not start again"; fi
else
    fail "ended while waiting: Android does not end it"
    open; sleep 10
fi
adb exec-out screencap -p > recreated.png

# What swiping it away from the list of recent apps does, first while it waits and then while it plays.
close() {
    task=$(adb shell am stack list | tr -d '\r' | sed -n "s/.*taskId=\([0-9]*\): $app.*/\1/p" | head -1)
    adb shell am stack remove "$task"
    if wait_for 40 gone; then echo "lifecycle: ok: $1"; else fail "$1: still running"; fi
}
adb shell input keyevent KEYCODE_HOME; sleep 5; close "closed while waiting"
start_again "opened after closing"
close "closed while open"

echo "lifecycle: how the game ended each time:"
adb shell dumpsys activity exit-info "$app" | grep -E "ApplicationExitInfo|reason=|description=" | tee exits.txt
grep -Eq "CRASH|ANR" exits.txt && fail "Android recorded a crash"
adb logcat -d > lifecycle.txt
grep -E "SDL/APP" lifecycle.txt | tail -60
grep -E "FATAL|Fatal signal|FORTIFY|fatal:|backtrace:|#[0-9][0-9] pc|Abort message" lifecycle.txt | head -40
[ "$failed" = 0 ] && echo "lifecycle: all good"
exit $((failed > 0))

#!/bin/sh
# key.sh CODE [HOLD_S] [MODS]: focus PCSX2's game window and press key code CODE (held HOLD_S seconds)
osascript -e 'tell application "System Events" to set frontmost of process "PCSX2" to true' -e 'delay 0.3' \
  -e "tell application \"System Events\" to key down $1" -e "delay ${2:-0.15}" -e "tell application \"System Events\" to key up $1"

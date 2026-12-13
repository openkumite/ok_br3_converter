#!/bin/sh
# snap.sh NAME: GS dump + screenshot of the current frame (Shift+F8), moved to ~/Downloads/br3_refs/NAME.*
SN="$HOME/Library/Application Support/PCSX2/snaps"
before=$(/bin/ls "$SN" | wc -l)
osascript -e 'tell application "System Events" to set frontmost of process "PCSX2" to true' -e 'delay 0.2' -e 'tell application "System Events" to key code 100 using shift down'
for i in 1 2 3 4 5 6 7 8 9 10; do sleep 1; [ $(/bin/ls "$SN" | wc -l) -ge $((before+2)) ] && break; done
sleep 1
png=$(/bin/ls -t "$SN"/*.png | head -1); gs=$(/bin/ls -t "$SN"/*.gs.zst | head -1)
mv "$png" "$HOME/Downloads/br3_refs/$1.png"; mv "$gs" "$HOME/Downloads/br3_refs/$1.gs.zst"; echo "$1"

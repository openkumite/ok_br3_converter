#!/bin/sh
# look.sh: a small capture of PCSX2's game window only
S=${BR3_REFS:-"$HOME/Downloads/br3_refs"}
mkdir -p "$S" || exit 1
id=$(swift "$(dirname "$0")/winid.swift" 2>/dev/null | awk '$2=="Bloody"{print $1; exit}')
[ -n "$id" ] || exit 1
screencapture -x -o -l "$id" "$S/look.png" && sips -Z 640 "$S/look.png" --out "$S/look_s.png" >/dev/null

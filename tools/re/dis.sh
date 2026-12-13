#!/bin/sh
# dis.sh ADDR [N]: N instructions of SLUS_202.12 at ADDR (MIPS, little endian, no colours)
elf=${BR3_ELF:-"$(dirname "$0")/../../output/raw/disc/SLUS_202.12"}
r2 -q -e scr.color=0 -e asm.bytes=false -e asm.comments=false -e asm.lines=false -e asm.xrefs=false -e asm.cmt.right=false -c "pd ${2:-60} @ $1" "$elf" 2>/dev/null

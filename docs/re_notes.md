# Bloody Roar 3 (SLUS_202.12) reverse-engineering notes

Working notes for the OpenKumiteBeast port of the game's front end (and later the fights). Decision (user):
**hand port to Rust over a RAM model, front end first**; checked against PCSX2 GS dumps.

**No emulation (user's rule):** no CPU interpreter, no recompiler, no GS/VU emulation in the engine. Each game
function is rewritten in Rust; the ported draw code emits the engine's own draw lists. PCSX2, GS dumps and save
states are outside reference tools only.

## Tools (`tools/re/`)

- `patch_ee.py SRC DST`: a copy of the executable with EE-only instructions made MIPS64 (`sq`→`sd`, `lq`→`ld`,
  `por`→`or`) so Ghidra's `MIPS:LE:64:64-32addr` decompiles it (13757 words patched).
- `Decomp.java LIST OUTDIR` (Ghidra headless post-script): decompile the functions at the addresses in LIST
  (clears every function's no-return flag first: Ghidra wrongly marks the operand decoders as non-returning).
- `Closure.java ROOTS OUTDIR [DEPTH]`: the call closure of ROOTS, one `<addr>.c` each, plus `graph.txt`
  (`addr depth lines callee…`). Calls through the handler table are not followed: list the handlers as roots.
- Headless run: `analyzeHeadless DIR proj -import SLUS_ee.elf -processor MIPS:LE:64:64-32addr -cspec default
  -scriptPath tools/re -postScript Decomp.java list.txt out` (then `-process SLUS_ee.elf -noanalysis` for reruns).
- `elf.py` (vaddr → file offset, `w(va)`), `subops.py` (every op's sub-op jump table), `dis.sh ADDR N` (radare2).
- PCSX2 driving (macOS): `key.sh CODE` (System Events key code; pad 1 = arrows, K Cross, Return Start, L Circle,
  J Square, I Triangle), `snap.sh NAME` (Shift+F8 GS dump + screenshot → `~/Downloads/br3_refs/NAME.*`),
  `look.sh` (capture of PCSX2's game window only), `winid.swift`.
- PCSX2: the game needs the software renderer (Metal asserts at boot): per-game ini
  `gamesettings/SLUS-20212_AA4E5A35.ini` = `[EmuCore/GS] Renderer = 13`. CRC AA4E5A35 = XOR of the ELF's words.
  PCSX2 wants the `.bin`, not the `.cue`.
- `okconv-br3 gsdump FILE.gs.zst`: the draws of a GS dump (uploads, every primitive: rect, UV, TEX0, colour, ALPHA).

## Executable

Sections: .text 0x100000..0x1f1884, .data 0x1f3980 (0x6d58), .rodata 0x1fa700 (0x11798), .sdata 0x20c400,
.sbss 0x20df00, .bss 0x20e080 (0xc344).

## Script VM

- Handler table: 45 pointers at 0x1f64a0 (`op00`..`op2c`); each handler switches on byte 1 (sub-op) through a table
  (`subops.py`). Handler signature: `(ctx, thread_regs, ip) -> next ip` (0 = the thread yields).
- Scheduler `FUN_0014efa0(ctx)`: `ctx+0x10` = VM block V. V+0x10 event mask (0x400 / 0x800 / 0x1000 timers at
  V+0x20/24/28, set V+0xc when they expire, then run V+0x14's code); V+4 = current thread id (0xffff0001 events,
  0xfffe0001 system thread); V+100 (0x64) = system thread ip; threads at V+0x60 + k*stride, each: +0 wait counter
  (8.8 fixed, minus V+0x2c per frame), +0x58 ip (`V+0xb8` for thread 1), +0x5c stack pointer, +0x54 last result.
  `ctx+4` = thread count. V+0x1c frame counter.
- Operand decoders: `FUN_0014a218` (one operand), `FUN_0014a3a4` (two). They return the operand's ADDRESS:
  0x00..0x17 thread register `regs + 4n`, 0x18..0x2f global `V + 4(n-0x18)`, 0x30.. via `FUN_0014a110` (system
  variables, immediates 0x3e/0x3f = pointer into the code), 0x40|n `[reg n + i32 word]`, 0x80|n
  `[reg n + reg(u16) + i16]`.
- op03: 0 / 1 move, 2 swap, 3 push (sp = +0x5c, predecrement), 4 pop (also into +0x54).
- Two-operand decoding (checked in the instructions): operand A's descriptor is byte 2, B's byte 3 of the same word,
  except when A takes the following word(s): A = 0x40|n or 0x80|n (one extension word) or A = 0x30..0x3f (a
  system variable or immediate): then B's descriptor is byte 0 of the word after A's (for a system variable that is
  the next word even though A has no extension word; the converter's disassembler gets this case wrong).
- Thread block (0x60 bytes, thread k at V + k*0x60): r0..r19 (r0 doubles as the wait timer, 8.8 fixed), +0x50 loop
  counter, +0x54 last result, +0x58 ip, +0x5c sp; +4 the per-frame hook code (threads 1 and >=2). Block 0 (V
  itself) holds the globals: g20 = V+0x50 = the work area, V+0x5c the code base (jump targets are relative to it).
- Scheduler order per frame: timer events (V+0x10 mask), thread 1's hook (V+0x64), then threads 1.. count-1: wait
  countdown by V+0x2c, run until an op returns 0; for k >= 2 the thread's hook afterwards. Returns the live count.

## Front end

- Title: `FUN_0016cf4c` "[ TITLE_Main ] Start.": subsystem init, `FUN_00149ce0("isshiki/title/title", 0x19, 0)`
  (load + start the script), then every frame `FUN_00124c04()` and `FUN_0011e788()` (vsync / flip) until state
  0xff (`DAT_001f421a`).
- Other screens: versus `FUN_0016d168`, loading `FUN_0016d4cc`, select `FUN_0012b8ac`, ending `FUN_0012b568`.
- TITLE.SEQ sprite records (in the script's data): 0x18 bytes `u16 type, u16 count, u32 image, u32 u, u32 v,
  u32 w, u32 h, rgba` (type 8 at 0x1690: TITLE.TI image 0, 640x240), type 0x10 at 0x1710 (rings, 512x256).
  Positions are pushed as floats (`op03.03`) and popped into object vectors (`op0a.0a [g20+0x300]` position,
  `+0x310` scale), the object made by `op1f.00 r2, #k, record` and placed by `op08.0a`.
- Closure sizes: scheduler + 45 handlers + title main = 880 functions, ~42k lines of decompiled C; the
  front-end scripts use 116 distinct (op, sub) pairs.

## GS (from the dumps)

- Field rendering: 640x240 per field (interlaced to 448 lines); the main menu frame: one 640x240 background
  (PSMT8 at TBP 0x1a44, CLUT 0x1a40), rotating rings (PSMT4 512x256, alpha (A-B)C+D = 0101 with vertex alpha),
  menu bars and labels from a 256x64 atlas; textures are uploaded right before their draws (88 uploads a frame).

## Port status (engine `src/fight/br3/`, 2026-11-26)

Done: RAM model (`ram`, `ram_map`), pool (`heap`: alloc, free, top, 64-aligned, record pools), tasks (`task`), the
VM (`vm`: scheduler, decoders, ops 00..04), `ops` (08 pointers, 0a vectors, 0f texture sets, 18.06, 1f sprites,
20.11, 22.04), texture sets (`texsets`), sprites (`sprite`: create, animation interpreter except motion modes
0x80/0x100, the scaled primitive only), display globals, the title's start (`title`), the draw list (`draw`).
Engine side: `formats/br3_ti.rs`, `render/ps2.rs` quads, `present/br3_front.rs`, `app/br3.rs` Mode::Front, the
harness `src/bin/br3vm.rs` (OKB_BR3TRACE=n traces instructions).

Result: the main menu's background and emblem drawn by the game's own script (positions match the GS dump).

Next (in order): the rotated sprite primitive (`FUN_0011630c`, sprite flag 0x10: the rings, 404 draws in 120
frames), text sprites (flags 0x20 / 0x1000, `FUN_001aea04` / `FUN_001112f0`), pads (`FUN_0011f140` / `0011eb58`:
the block at 0x1f4c30), why the title phase is skipped (trace), ops 16.xx (sound?), 20.00/01/03, 14.xx, 06.02/03,
22.16, 1f.06, the GS ALPHA / ABE state (`0x1f4e10`), then the other screens (SELECT.SEQ, EASYSEL.SEQ, versus,
loading), sound banks, movies (MPEG-2).

Notes: the converter's op layout table is wrong for some ops (1f.02 is "D2 W", not "D2 W W"): ported ops compute
their own length. The sine table is the heap's first block (built at boot, 16384 floats). gp = 0x213ef0.

## Game flow (found 2026-11-26)

- Top level `FUN_001bade0` (the program's main after boot): init, then a state machine on `0x1f4218`: 0 init, 1 the
  logo movies (ACT, HUDSONCI .PSS), 2 the opening movie (BR.PSS), 3 the title (`FUN_0016cf4c`), 4 the VS demo
  (`FUN_0016d168`), 5 the fight, 6 loading (`FUN_0016d4cc`), 7/8 watch, 9 extra modes, 10 exit.
- Character select runs INSIDE the title loop: the flow tasks made at boot by `FUN_0012a9a8(0)`: `0x12c3b4`
  (priority 2: each frame `FUN_0012ccfc` = when `0x1f5288` & 0x40, `FUN_0012cb04` (when only the 2 flow tasks are
  left, by mode `0x1f5292`: 1/4 → `FUN_0012b8ac(8,0)` = run `isshiki/select/select` with priority 3), then the
  players' state machines (`FUN_0012f5f8` on 0x58-byte records at 0x1f5394, count 0x1f52c0), `FUN_0012be24`,
  `FUN_0012c940`; message 2 by `0x1f528c`), `0x12c568` (priority 0x1e: the players' overlays).
- Mode globals (scripts reach them as system variable 0x3c = 0x1f5288): +0 flags, +4 (0x1f528c), +0xa mode
  (0x1f5292), +0xc (0x1f5294), +0xe (0x1f5296).
- Task messages: `FUN_00124d2c(msg)` calls every task's update with msg (bit 1: end), `FUN_00124cf4(t)` runs one
  task's update with 0. op 14 = sound (14.00 BGM bank 0x103, 14.05 SE bank 0x300, 14.0a bank 0x303).
- The menus' items, ARCADE → the title's tasks end (message 1) → select. Port state: title, main menu (bars, rings,
  text, cursor) run from the game's scripts; next: the flow tasks, then SELECT.SEQ.

## Character select (2026-11-26)

- Approach changed (user): only the screens must look like the game's; the flow between screens is the engine's own
  (`fight/br3/title.rs` `front_frame`: the title's ARCADE (mode word 0x1f5294 = 2 + cross/start) sends message 1 to
  every task; once none is left, the memory is reset and `select_start` runs `isshiki/select/select` (priority 3,
  front, V+0x68 = 1) after setting the state the select reads (options defaults 0x1f4bb0, mode words, player records
  0x1f5394 with player 1 in, the arcade ladder 0x1f52d4)). With these the scripts' work array matches the reference
  save state exactly.
- SELECT.SEQ: thread 1 broadcasts message 1 and ends itself; its exit event (mask 0x200, code 0xae4) starts the screen's
  children (02.01). 20.12 reads the word 20.11 stores (0x20d5f0; 0 in play) and picks the select path.
- Ops ported for it: 02.02/04/06/07/0c/0d/0e (task messages: broadcast, one task, counted), 20.02 (menu cursor), 20.0f
  (remove a menu item), 20.12, 22.05 (text in the UI font at a stacked position/scale, pops 2), 22.16 (unlock queries:
  0x1f4bd0.. words, 0x1f5518/551c, 0x20d5f4).
- Still missing on the select screen vs the reference: the big 1P portrait, the name plate (YUGO THE-WOLF), the 1P
  cursor, PRESS START BUTTON (the flow overlay task 0x12c568 → 0x12ee8c), the VS glow (blend modes). Unported there:
  11.02 (motion set load), 14.xx (sound), 16.08/09/0b, 1f.0d (filled rect, same routine as the fade 0x114eb8), sprite
  flag 2 (projected sprites, 0x117f38).

## Select → VS screen (2026-11-27)

- Sub-op tables were misread by one in places: op 1f: 0x1594ac = 1f.0b (the system font's place), 0x159524 = 1f.0c
  (a filled box: centre a, b; popped w, h, colour, draw flags, depth), 0x159610 = 1f.0d (C screens: 0 the VS screen
  0x1af68c, 1 0x1b0410, 2 a loading overlay 0x1b8084). op 23: 0x15c2a8 = 23.02 (the fighters' word 0x1f54f8[a]),
  0x15c2d0 = 23.03 (flow event a: 0x1f528c = a, message 2 to every task; 3 = on to the fight).
- The GS draws the front end with a depth test: the port sorts the frame's 2D by depth (stable), e.g. the costume
  panel's text (depth 0x1fffffe) over its box (0xfffffe).
- Select's choice: player record +0xa the character (the program's order: 1 ALICE .. 12 YUGO, 13 KOHRYU, 14 URANUS,
  the names at 0x1f5c92), +0xc the costume; the arcade's opponent 0x1f52ae, the stage 0x1f52b8, the stage count
  0x1f52ba.
- The VS screen (0x1af68c) is made of sprites from the program's records (stage picture 0x1f7b90 by stage, bands
  0x1f7bd0/7bf0/7c10, portraits 0x1f7c50.. and names 0x1f7e10.. by character, VS 0x1f7bb0, sweep 0x1f7c30) placed
  through the spawn vectors at 0x1f4070/0x1f4080, plus its texts (0x1b0098: the title by mode, "NOW LOADING...").
  It is created by the fight's common script (CMN/001/0000.SEQ, 1f.0d #0); the port starts it from the engine's flow.
- The overlay task 0x12c568 → 0x12ee8c: per player out of the game, "PRESS START BUTTON" (0x8040c0c0) / "AWAITING
  CHALLENGER" / "GAME OVER", blinking on the record's counter +0x18 (% 60 < 31), at x 0x18 (port 1) or 0x178, y 0x1c.

## The fight (started 2026-11-27)

- Not main-loop state 5 (that is a debug settings menu, 0x1c2e48..). The fight runs inside state 6 after the select:
  0x12aedc sets the fighters up (0x136ad4 player side from its record, 0x136b78 the computer's): each fighter is the
  script `CHR/<code>/0000` (codes at 0x1f8de0 by character number) at priority 0x13, its object = the script's work
  area (V+0x50), made by 0x1369d0 and kept at 0x1f54f8[side]; then 0x12fc74 runs `cmn/001/0000` at priority 3 once.
- Port: fight/br3/battle.rs (that start), model.rs (TTM made usable: 0x172b44 without the VU1 packets: relocation
  0x100ba4/0x100900 plain, 0x108694/0x1083f0 boned, part flag 8 0x106ca4, TEX0 TBP/CBP + texture base 0x107c78),
  motion.rs (MOT banks list 0x20f290: 0x179be0 load, 0x179e98 find, 0x179e04 record, 0x179c78 relocation; op 11.02).
  The "sprite sets" list of the title's start is this motion list.
- The fight closure (from 0x1c2e48/0x1c8450/0x1bf170/0x1bfe18 roots) is 785 functions; the real fight's own code is
  reached from the ops. Ops the first 120 frames of a fight meet, not ported yet: 05.11, 06.16, 07.02, 0e.0a, 10.xx
  (models: 0x16e24c.., 0x1701ac, 0x170688, 0x170924, ...), 16.0c, 18.07, 19.00-0b, 1a.0a, 22.0a, 23.07, 25.00,
  28.00-05, 29.00, 2b.00/0d.
- Road: (1) the model/motion ops and the fighters' pose (the game's bone matrices in RAM, skinning per the
  converter's ttm.rs notes), (2) 3D drawing of the models from RAM (engine renderer, no GS), (3) the camera and
  lights ops, (4) stage scripts and stage models, (5) collision, damage, guard, throws, beast mode (the C the
  scripts call), (6) HUD (life bars, timer, round calls), (7) CPU AI (chr/*/tbl00.bin, pad%02d.bin tables),
  (8) sound.

## Modes and options (2026-11-27)

- Main menu mode words (0x1f5294): 2 arcade, 3 versus, 4 practice, 5 survival, 9 options. Fighting modes all go
  through SELECT.SEQ (versus: player 2's record in; the VS stage select is in the select script: 22.0c sprite-font
  text, 20.14, 24.00/02).
- Options sub-screens: game settings, sound options, play data, pictures, save options run from TITLE.SEQ; the
  controller configuration is the program's task 0x1ac000 (op 20.0a starts / waits); CPU battle mode is the easy
  settings task 0x1b881c mode 3 (op 20.0b) on the program's list menu 0x124138/0x12416c (handler 0x1ba42c; modes
  0-2: 0x1b8fbc, 0x1b9458, 0x1b9c60), starting it sets main-loop state 8 (watch: CPU against CPU).
- Op table fixes: op 20 index 0xa = 0x159cd0 (task start/wait), 0xb = 0x159d4c (easy settings), 0xc = 0x159dbc,
  0xd = 0x159f50 (0x1b4068: play data pages, a jump table at 0x206980), 0xe = 0x159f7c (memory card task 0x1c7780 /
  0x1c77ec), 0xf = 0x15a028 (item removed, slot -1), 0x10 = 0x15a0c0 (item removed, slot 0), 0x11 = 0x15a15c,
  0x12 = 0x15a188, 0x13 = 0x15a1ac, 0x14 = 0x15a224.
- Boot state the port now makes (Machine::new): options defaults (0x1bb24c), button layouts (0x13deb0 from
  0x1f6180), modes' words and players' records (0x12ac2c / 0x12e7e8). Not yet: rankings (0x12dfbc / 0x12dec0).
- Left: the memory card screens (0x1c77ec and its 15 helpers; back them with a file), play data pages (20.0d),
  movies (PSS: MPEG-2 + ADPCM), the fight (see "The fight"). The pose: 0x16eb68 (VU0 macro code: port from the
  disassembly, tools/re/vu0.py names the macro instructions), model objects 0x16df58 (op 10.00), 0x16e24c (10.01).

## The fight's C code, ported by address (2026-11-27)

- The engine ports the program's fight code function by function into `src/fight/br3/prog/` (engine repo): the
  function at address A is `Machine::f_AAAAAA`, its arguments the argument registers it reads (u32 integers, u64
  where the EE passes a packed 64-bit value, f32 floats), its result v0 (u32) or f0 (f32). The signatures come from
  the disassembly (`tools/re/sig.py`, 64-bit arguments `tools/re/sig64.py`), stubs for every function the fight
  reaches (`tools/re/closure.py 125000 147000 <roots>`: 354 functions, ~45k instructions, plus ~100 helpers outside).
- Files by address range: b125 (collision shapes, table 0x1f5090), b12b (game flow, rounds, records), b131 / b135 /
  b138 / b13b (the fighters), b13f / b142 (op 2b overlays, op 28 / 29), bgfx (the GS packet library as its effect:
  GS registers into `Machine::gs_regs`, primitives into the 2D draw list), bsys / ext_gen (other subsystems), ext
  (C library soft-float helpers as f64, wrappers of what the port had). `dispatch.rs` maps addresses to functions
  (tasks' updates, function pointers).
- Fighter objects: the fighter's work area (its script's V+0x50) keeps its forms' model objects at +0x34/+0x3c
  (human), +0x6c (beast) ...; 0x1338f0 (27.08, also from 26.00) makes the current form's object the one at +0x110
  that 26.04 poses (0x136fe0). The debug display menu (0x1bc488) sets 0x1f4b74 (bit 0: every object drawn by the
  objects' task 0x16af98; only created by debug main-loop states).
- Drawing in the app: each model part of the frame's `Draw3d` is uploaded once as a mesh skinned one joint per
  vertex (the game's matrix index), the game's live matrices are its palette and its view x projection is mapped to
  the window's clip space (x, y about 2048 over 0x6c0 / 0x790 like the 2D, Z/W in [zmin, zmax] with the near end the
  largest).

## The fight running (2026-11-30)

- `br3vm DATA fight N` (OKB_BR3FIGHT=p1,p2,stage) and the arcade flow from the select run whole matches on the
  ported code: placement, CPU AI (op 2c), beast forms, hits, life bars and gauges (task 0x146ae8), timer, round
  marks, YOU LOSE / win poses, CONTINUE?. Every character and stage tried loads and fights.
- Models are drawn when the game sends them to the GS: 10.04 (0x170688) with the camera, 10.11 (0x170880) through
  the shadow's view x projection (0x1f47e0 x 0x1f4590): the CHR/xxx/0001 / 0011 models are the fighters' shadows
  (bones copied by 10.10 0x16fc88). Compiling (10.0a/0b/0c) only prepares packets.
- Boot: 0x1bb310 sets the display flags 0x1f4b74 = 0x3d5; bit 2 makes the fighters' scripts draw their bodies.
- PS2 floats have no inf/NaN: `prog::ps2_div` (division by zero gives +-MAX).
- VU1 packet patching (0x105028, 0x10bf90 family) is left out: prebuilt packets in effect models are not relocated.
- Debug tools (br3vm): OKB_BR3WATCH=addr (writes with backtraces), OKB_BR3NANWATCH=lo,hi, OKB_BR3PROBE=x,y,
  OKB_BR3TRACEAT=frame,count, OKB_BR3CULL, OKB_BR3SKINMARK, OKB_BR3TRISTATS; the app: OKB_BR3START=fight,
  OKB_BR3SHOTS=n,m (frames saved from the PS2 renderer).

## Continue, GAME OVER and back to the title (2026-11-30)

- The boot's system tasks (`0x12a9a8(0)` in `0x1bade0`, after `0x1c50c8`): `0x12c3b4` (priority 2, the battle
  manager's frame: the arcade's flow, the continue countdown 0x12beec, the select / story / fight sequencing) and
  `0x12c568` (priority 0x1e, the players' overlays and the screen fade `0x12c6c8`). Ported in `prog/w4a.rs`; they
  run across every screen (the engine re-creates them with their data when it rebuilds the pool between screens).
- A screen ends as the title loop `0x16cf4c` does it (it hosts the title, the select, the story and the fight):
  `0x1f421a` 0xf0 (set e.g. by `0x12cb04` after GAME OVER) sends message 1 to every task and becomes 0xf1; at 0xf1
  the loop waits for `0x12c914` (the fade over: frame > length + 10, which clears the kind 0x1f4270) then 0xff.
  The main loop then goes state 3 -> 4 (the VS demo 0x16d168) -> 2 (the opening movie) -> 3; the engine goes
  straight back to the title (movies and the VS demo are not ported).
- `0x123b00` (the pool's consistency walk, run every frame by 0x12cb04) loops forever on a broken block ring: the
  model copies' VU1 packet headers `0x1011e8` (0x50 bytes) and `0x108924` (0x30 bytes) must be built at their real
  size, because the texture scroll of a part (0x10743c / 0x107510) is written at the part packet's +0x10.
- With the system tasks the arcade shows the character's story picture between the select and the fight.
- The arcade's story screen is `isshiki/ending/ending` (the prologue before the first fight): its text is a sprite
  with flag 0x1000 drawn by 0x1ac708 through the system font 0x1112f0. The fonts (CMN/SCE20I22.GF, SCE24I26.GF)
  load only with the file layer on the disc (0x119b48(1) at boot: the mode 0x20df0c 1). Glyphs go through a GS
  upload (0x111134 -> 0x113e48), so the engine builds each glyph's texture from the slot and the font CLUT
  (16 colours of 0x40 bytes at *0x20c424, by the CSA at 0x1f4e50). Its narration STR/M16.PCM is not in the export.

## Lighting: the VU1 microcode (2026-11-30)

- Microcode: VU1 program sent at boot by 0x1000c0 (DMA chain 0x1f1890: MPG blocks at 0x1f18c0, 0x1f20c8, 0x1f28d0,
  0x1f30d8 to VU addresses 0x000, 0x100, 0x200, 0x300; 0x315 pairs, file offset 0xf28c0). 0x1000c0 also fills the
  table of MSCAL codes at 0x1f3ac0..0x1f3e20 the primitive builders send (lit entries 0x10, 0x4f, 0x84, 0xcb; unlit
  0x56, 0x1ae, 0x1ee, 0x1e7, 0x215; 0x256 copies a ready GIF packet). Lighting subroutines 0x281 / 0x2a3.
- Header packet (0x101150, VU addresses 0..12): view x projection (0x1f4590), the normal light matrix rows 0..2
  (0x1f4760, SDK NormalLightMatrix: -normalised directions, transposed; the rows' w hold the fog: F = clamp(L0.w +
  L1.w / w, 0, 255)), the light colour matrix rows c0, c1, c2, ambient (0x1f47a0, 1.0 = byte 255). 0x1f3ea0 / 0x1f3eb0
  are the clip bounds (vf17 = 0, 0, 1, -1; vf18 = 4096, 4096, 16777215, 128), 0x1f3e70 / 0x1f3e60 VIF codes.
- Per lit vertex: n' = B (bone or model matrix, 3x3, not renormalised) n; I_j = max(0, n' . towards_j);
  C = sum I_j c_j + ambient; RGB = FTOI0(min(V.rgb x C, 255)) with V the primitive's colour bytes (one per
  triangle, alpha 128).
- Lit primitive types (their packets carry the vertex entry +0, the normal): 0x18, 0x1a, 0x1b, 0x1c, 0x1f, 0x20,
  0x22, 0x25, 0x26, for models with or without bones; the types 0x10 below them (4, 6, 7, 8, 0xb, 0xc, 0xe, 0x11,
  0x12) carry positions only and are unlit.
- Stages draw some models by part groups: 10.13 picks the group (part flags), 10.14 sends the header, 10.16 / 10.18
  the parts (0x105a70 / 0x105834): stage 001's ring and balustrade (STG/001/0200) are drawn that way, one group
  before the fighters and one after.

## Hits and the camera's part test (2026-11-30)

- 0x120950 (boot, the maths library): the unit matrix at 0x1f41c0, then the sine (gp-0x7a1c, 0x4000 floats), arc
  cosine (gp-0x7a18, 0x4000 halfwords x 10430.378) and arc tangent (gp-0x7a14, 0x800 halfwords) tables. The attack
  capsules (flag 8) are placed through 0x1f41c0: with it zero every attack collapses to the origin and almost no
  hit lands (the hit test 0x13a8a4 -> 0x1272b0 -> 0x1283a4).
- Health: fighter +0x254 the maximum (handicap applied, 200 by default), +0x240 / +0x244 / +0x248 the damage taken
  (0 = full), +0x258 the damage pending; +0x18 +0x2e an optional starting value (debug).
- Op 10.13 is 0x1707bc(object, mode): modes 0 / 1 the camera test 0x106dc8 (set, the object's matrices, view x
  projection 0x1f4590; mode 1 also sets flag 4, not drawn), 2 / 3 0x106ce8 (parts with flags 0x24 both / neither).
  0x106dc8 per part (by bone record with bones: 0x90 bytes, +0xe the part, bounds +0x60 / +0x70 / +0x80; without:
  the part's +0x50 / +0x60 / +0x70) with flag 8: hidden (0x20, and 4 in mode 1) when its centre projects off the
  window 0x1f3e90 (1408 < X, Y < 2688, Z > 0) and is behind or 7+ of its corners are off, or when the centre's
  depth exceeds the frame's reference (0x20e4c8) less 16. The reference is 0x106c28 (op 19.0b): the point
  1.25 A - 0.25 B (camera records 0x1f4520 / 0x1f4530) through the view x projection. VU0 microprograms 0xd3 / 0xe0
  / 0xa1 do the projection and the window test.
- Stages draw the near walls through that test: stage 001's pillars and balustrade vanish when they stand between
  the camera and the fighters.

## Continue and the arcade's ladder (2026-12-01)

- A fight's end leaves the battle manager's flow word 0x1f5288 with 0x40: the system task's 0x12ccfc then runs
  0x12cb04 each frame until only the two system tasks are left and no fade is pending. By the flow state (+0xa):
  1 / 4 (continue taken) back to the select (0x12b8ac(8, 0) starts `isshiki/select/select` with +0x68 = 0, and the
  select runs the next fight itself); 2 (no continue) 0x12bbf0: 0x1f421a 0xf0 and the title; 3 / 6 (a win) the
  next ladder entry (0x12bb34 / 0x12a538) and the fight again (0x12b964 with 0x12aedc making the fighters).
- The engine runs this step on an empty screen (`Screen::Flow`) instead of choosing the next screen itself; the
  VS screen between arcade stages (the main loop's loading state) is not shown yet.
- br3vm: OKB_BR3DAMAGE=k=v (fighter k's damage kept at v at least), OKB_BR3SCRIPTS=1 (scripts started).

## VS screen, demo, ranking, memory card, movies (2026-12-01)

- Every fighting mode's fight is started by the game's flow (0x12cb04 / 0x12b964 / 0x12aedc); the VS screen is the
  task 0x1af68c the fight's common script starts (op 1f.0d with 0 at CMN/001/0000 0x97c4): it waits 20 frames
  (op 01.00 0x14) then the fade (23.07) and its state 2, then the script loads the fight at once. On the PS2 the
  loads block, so the display keeps the VS screen's last picture ("NOW LOADING...") until they end; the engine
  holds that picture 180 frames.
- 2D depth: the GS's Z24 keeps the low 24 bits of a sprite's z (z + 0xffffff); the VS screen's caption and NOW
  LOADING... (2D library text, z 0x1fffffe -> 0xfffffe) are over its pictures (0x1fffff4.. -> 0xfffff4..).
- Main loop 0x1bade0 (state 0x1f4218): 0 -> 1 logos (ACT.PSS, HUDSONCI.PSS, skip mode 3: none) -> 2 opening
  (0x12b7a8: 0x1f5296 = 7; BR.PSS, skip mode 1: any button) -> 3 title loop (0x16cf4c, which hosts the select, the
  story and the fights) -> 4 VS demo (0x16d168: mode 1, a random stage 1..9 and two random computer fighters by
  0x136b78(side, 0x10, chr, costume, 0, 0x4b, 0), +0x124 |= 2) -> 2. A flow's end (0x12bbf0) sets 0x1f4218 = 0:
  after GAME OVER the logos and the opening play again.
- The ranking screen (0x1b0410 family, "menu2") is started by op 23.06 (0x12b41c) from the demo fight's common
  script; Play Data in the options draws its tables itself. 0x12d124 clears the records (0x1f5578, 0x710 bytes)
  at boot. 0x1a97a0 (op 20.13) splits the total play time 0x1f5c24 but never formats it (no sprintf there).
- Memory card: the game's save / load (0x1c5xxx..0x1c8xxx) ported; libmc (0x1e4xxx) answered by the engine as a
  formatted 8 MB card backed by a directory (`<install>/memcard/BASLUS-20212file1/`).
- Movies: the stream library's 0x1c9e64 is the engine's movie state; skip modes (0x20de10): 0 start pauses and
  0x40 skips, 1 any of 0xf9ff, 2 0x12c290(1), 4 0x840 at once, 3 none; 0..2 only after 0x15 pictures; 0x20de0c
  loops until skipped. The runtime export copies STR/*.PSS into movies/ (the engine decodes MPEG-2 itself).
- Stage 7 (subway): STG/007/0500 is a train of two cars passing between the camera and the fighters (dark,
  alpha blended by the game's own settings): a scripted foreground effect, not a fault.

## Sound driver: reverb, fades (2026-12-01)

- SSM commands: 0x10b [core mask, 1 on / 2 off] (boot: [3, 2] off), 0x104 [mask, bytes depth, mode, delay,
  feedback] (a fight's start: depth 0x32, mode 4 studio C, EVOL = depth x 0x7fff / 127), 0x401 [stream, fade]
  (count down per 1/60 s, volume = count x 127 / fade). 0x30e and 0x105 re-set every playing voice's volume / pan.
- A voice is wet when its bank entry has flag 2 (1121 of 1183 entries) or its request has flag 8 and a reverb byte.
- Presets: libsd's table (LIBSD.IRX file offset 0x3fe4, as ps2sdk's effect.c). Engine: src/audio/reverb.rs.

## Main loop corrections, trails, the whole arcade (2026-12-01)

- The arcade (and every menu mode) runs inside the main loop's state 6 (0x12b7b8 case 0 sets 0x1f4218 = 6 and
  0xf0 from the title): the loading loop 0x16d4cc (isshiki/loading, 0x12b8ac(8, 1): the select). When it ends the
  main loop runs 0x16c2c4(6) (the auto save: records changed 0x1f5598 (0x12d194) and AUTO SAVE 0x1f4bcc) then
  state 3: the title. 0x12bbf0's 0x1f4218 = 0 is overwritten; GAME OVER does NOT replay the logos.
- State 1 is: 0x16c2c4(5) (the card's check: job 5 loads the save, "Now loading. / Load complete."), ACT, HUDSONCI,
  0x16c568(0) (the legal text, system font, 0x168 frames), then state 2 (0x12b7a8, BR.PSS).
- Boot defaults: 0x1c0d0c, 0x1c131c(5, 0xc, 7) (0x1f4b84..0x1f4bae), 0x16d768(0x1f4500) (camera record, default
  lights 0x1f4650.., colour state 0x10/0x10/0x20 = the clear colour, fog 9000..10000).
- Trails: 0x1a5ca0 (task) / 0x1a5fc0 / 0x1a6104 / 0x1a6a88 / 0x1a7204 / 0x1a7824, Gouraud triangles (Kohryu's
  swipes, Busuzima's tongue). Without the task the fight never ends (stage 5).
- Sprite motion modes 0x80 / 0x100 (0x1ad474): a random point of the command's box turned by a fighter's bone
  (side +0xc, slot +0x10 through 0x16e40c).
- With these, `br3vm fight` with OKB_BR3GOD=0 OKB_BR3DAMAGE=1=199 runs all 10 arcade fights, the character's
  ending, END.PSS and back to the title.

## The models' GS blends (2026-12-07)

- A 3D model's blend is the GS's (A - B) x C + D from the ALPHA register the game set when it sent the model (with
  PRIM's ABE). The forms the fights use: 0x44 (Cs - Cd) x As + Cd (the bodies, texels opaque: drawn alpha tested),
  0x64 (Cs - Cd) x FIX + Cd (shadows), 0x48 / 0x68 Cs x As|FIX + Cd (glows; a super's sphere fades in by FIX
  0x18..0x45), 0x62 (0 - Cs) x FIX + Cd (the dark parts taken away). The engine took 0x68 as Cs x As + Cd (the
  sphere at full strength: an opaque white ball) and 0x62 as opaque (a grey ring): `fight::br3::draw::gs_blend`.

# ok_br3_converter (`okconv-br3`)

Rust CLI that converts the assets of **Bloody Roar 3** (PS2, USA or Europe) into modern formats and builds an HTML5 gallery to browse them.

Both the gallery and runtime exporter read the US (NTSC-U, `SLUS_202.12`) and European
(PAL, `SLES_502.03`) discs. Runtime conversion verifies the boot target in `SYSTEM.CNF`
and keeps the executable's tables, without its code, under `game/`. The format 2 manifest identifies the
disc as `Bloody Roar 3 (USA) SLUS-20212` or `Bloody Roar 3 (Europe) SLES-50203`.
The player must support the corresponding regional executable.

Requires: Rust (2024 edition), `ffmpeg` on PATH (for music/video/SFX compression).

## Usage

```sh
cargo build --release

# extract + convert everything (about 25 s), output goes to ./output
./target/release/okconv-br3 all "game_raw/Bloody Roar 3 (USA).bin"

# browse at http://127.0.0.1:8080
./target/release/okconv-br3 serve
```

To export a pack for OpenKumite without ffmpeg, run either command in a fresh output directory.

```sh
./target/release/okconv-br3 runtime "game_raw/Bloody Roar 3 (USA).bin" -o ../okb3_export
./target/release/okconv-br3 runtime "game_raw/Bloody Roar 3 (Europe).bin" -o ../okb3_europe
```

As a library: `ok_br3_converter = { path = "...", default-features = false, features = ["runtime"] }` gives
`runtime::Converter` (input: any `disc::Sectors`, output: any `runtime::Sink`, step by step; builds for wasm32).
Features: `cli` (default: the command line tool, gallery, ffmpeg), `threads` (rayon), `runtime`. The runtime data's
layout is in `src/runtime.rs`; music is SPU ADPCM (`.adp`, `src/adpcm.rs`, a pure-Rust encoder).

Other commands:

| Command | What it does |
|---|---|
| `list <image>` | List disc files and IMAGE00 archive entries |
| `extract <image> [-o out]` | Dump raw files to `out/raw/{disc,image00}` |
| `convert [-o out] [--only texture,audio,model,misc]` | Convert extracted files, rebuild manifest + gallery |
| `serve [-o out] [-p port]` | Static server with HTTP Range support |
| `runtime <image> [-o out]` | The runtime data for OpenKumiteBeast |

Accepts raw `.bin` (MODE1/MODE2 2352) or `.iso` (2048) images.

Gallery: model and level cards get thumbnails rendered in the browser on first view (cached in IndexedDB).
Levels open in a free-fly camera (drag to look, WASD move, Q/E down/up, Shift fast, wheel speed, Y toggles orbit).
Browser Back/Forward close the viewer and return to the previous category; the logo goes home.
Fighter models have a **Beast form** button (B) and a **Costume** menu: the viewer swaps model in place, keeping
the camera and the playing animation (mapped to the other form's version, ID +/-200) at the same moment.
Transforming plays the game's own sequence (fighter script motion 0x1a, sound 0x127 = GAME/040, common effect script
CHR/CMN/1000.SEQ entry 12): roar, purple shock ring and crown at frame 0, white burst, light crown and 8 streaks at
frame 14 (when the model swaps), 3 fire arcs at frame 32. It follows the viewer's speed slider and pause.
The **Menu demo** tab is an interactive rebuild of the game's front end from its own assets: boot movies
(Activision, Hudson, opening, as the USA release plays them), title,
main menu (labels from `TITLE.SEQ`), character select with costumes and announcer voices, CPU roulette, stage
select, VS screen, loading / GET READY / FIGHT, options (game settings, sound test with BGM and SE players,
pictures with each fighter's ending played from `ENDING.SEQ`: M22, picture fades, dialogue lines that
wait for a button or time out, and the FMVs). A side bar jumps straight to any screen; arrows / Enter / Esc or the
mouse drive it. Sprite positions are reconstructed, because the scripts that place them are only partly decoded.
Music follows the game's scripts: the title and main menu stream M11, character select / stage select / VS play
the M12 sound-bank loop (stereo pair, SPU loop point), and the fight starts the stage track (stage N plays M(N+1)).

Stage animations from the game play in the level viewer (Stage 001's animatronic dinosaurs cycle through their
idle clips); untick "Animate stage" or press N to switch them off.

## Output

| Source | Output | Notes |
|---|---|---|
| `*.TI` textures (382) | `images/**.png` (2592) | PSMT4/PSMT8 with CSM1 CLUTs, PSMCT24/32; models honour TEX0 TCC (texture alpha on/off) and TEX1 nearest/linear filtering |
| `*.TTM` models (438) | `models/**.glb` (441 + 9 stage scenes) | skinned, textured; glTF validator clean |
| `*.MOT` motions (20) | animation clips inside character `.glb` | ~300 clips per fighter (own + shared), in every costume |
| `STR/M*.PCM` music (18) | `music/*.ogg` (Opus) | 48 kHz stereo, 0x200 interleave |
| `STR/*.PSS` FMV (4) | `video/*.mp4` + `.jpg` | H.264 + AAC, audio demuxed manually |
| `SE/*.CFG + .WFP` banks (45) | `sfx/**/nnn.wav` + `.ogg` (1151) | Sony HD bank + SPU ADPCM, loop points kept |
| `*.SEQ` scripts (71) | `data/**.SEQ.json` | VM bytecode disassembly |
| `CMN/*.ICO`, `CMN/*.GF` | icon `.glb`/`.png`, font atlases | PS2 memory card icons, JIS X 0208 fonts |
| ELF tables | `data/names.json` | character / beast / stage names |

## Layout

```
src/lib.rs             the library (features cli / threads / runtime)
src/main.rs            CLI, convert driver, manifest merge
src/runtime.rs         runtime::Converter: OpenKumiteBeast's data, step by step
src/files.rs           the game's files in memory (Files), outputs (Out)
src/adpcm.rs           SPU ADPCM encoder, .adp music files
src/disc.rs            raw CD sector reader + ISO9660
src/archive.rs         IMAGE00.TBL / IMAGE00.DAT
src/asset.rs           shared Asset/Ctx types (manifest schema)
src/gallery.rs         manifest.json/js, index.html, HTTP server
src/formats/texture.rs TI decoder
src/formats/model/     TTM (ttm.rs), MOT (mot.rs), glb writer (gltf.rs)
src/formats/audio/     SPU ADPCM + HD bank (spu.rs), PSS audio (pss.rs)
src/formats/misc/      SEQ disassembler, ICO, GF fonts, ELF names
gallery/index.html     single-file gallery (three.js 0.170 via CDN)
```

Format specifications are documented in the doc comments of each module.

## Known limitations

- Motion clips have no names in the game data. Clips keep their ID (`motNNN` own bank, `cmnNNN` common bank; the
  two share one ID space and an own clip overrides the common one) plus a readable label inferred from the clips:
  e.g. `cmn016 crouch`, `mot144 attack`, ID+200 = beast-form version. Labels are best-effort, not from the game.
- Shared clips are attached to both human and beast forms; SEQ scripts that select them are only partially understood.
- PS2 2x vertex color brightening is clamped.
- The game sets effect blend modes in code. Effect textures that are opaque on a black background are tagged
  `extras.br3_blend = "additive"`; the gallery renders them additively, other viewers fall back to alpha blending.
- Faces use the neutral expression (table 0 of the 13-bone face tables in each character's `0000.SEQ`);
  the other expressions are exported as `face:NN` clips (block number in the table) and the viewer's Face menu
  plays them over any body animation. Beast forms have no expression table.
- Weighted vertices are placed exactly as the engine does (quaternion slerp of the bone rotations,
  translation from the `ref_mask` bones); glTF viewers animate them with linear blend skinning, which
  differs slightly in extreme poses.
- Script-spawned stage props are placed from the stage scripts: Stage 004's three deck crew and Stage 006's five
  crows (x2 scale). Three of the crows spawn at a random point in a box in the game; they are spread through it.
- Physics-driven chains (e.g. Alice's shoulder ribbons) stay in their straight rest pose, and Busuzima's beast
  tongue is shown fully extended (the game shows it only during the tongue attacks).
- Stage names for `STG/001..009` follow stage-select order and are probable, not proven.
- About 28% of SEQ bytes are best-effort decodes (marked `?`).

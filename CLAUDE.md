# CLAUDE.md — Ignition in Rust

Hand-over for future sessions. What is done and what is open: **PLAN.md** (keep it current).

## Goal

A native port of Ignition (1997, Unique Development Studios; US rerelease 1999) with recomp_kit: the player's own EXE recompiled to native
code (Cranelift), Windows and DirectX in Rust (`win32` crate), playable on Windows and Linux.
Only code is shared; players supply their own game files. **Never commit anything derived
from the EXE** (translated code, extracted data). `game_files/` is git-ignored. Function
boundaries (`data/functions.json`) and our notes by address (`data/symbols.txt`) are fine.

## Rules

- Confirm before anything outward-facing or destructive (pushing, deleting).
- Clean Rust first, performance later.
- The GPU is never the limit with this old game: a low frame rate is CPU side (game code,
  our code, draw calls, driver). Measure (recomp_kit GUIDE 8a).
- Better than the original: glitches are fixed whether or not the original has them.
- No environment variables for what is tested by hand (cheat keys: Cargo feature
  `cheats`, never in a release; settings: menu or registry). Replay recordings with exactly
  the settings they were made with.

## How it works

- The framework, copied from recomp_kit into `crates/` (`recomp`: discovery, lifter, JIT,
  runtime; `win32`: the Windows layer; `tools`: `rtools`). This project's own copy: change it
  freely, with a test for the lifter (`crates/recomp/tests/`). recomp_kit's docs/GUIDE.md is
  the way through a new port, docs/LESSONS.md the known traps. A fix that other games need
  too: also into recomp_kit (ask the user).
- `src/lib.rs`: `Identity` (names, paths, registry key, CD) and `impl Game` (functions,
  self-modifying code, hooks, extensions), as `GAME` for the program (`src/main.rs`) and the
  launcher.
- `launcher/`: the launcher (recomp_kit's `crates/launcher`, egui), a workspace of its own:
  `cargo build --release --manifest-path launcher/Cargo.toml`, its exe next to the game's. Its
  look is ours (`launcher/src/look.rs`): only drawn shapes and the OFL font in
  `launcher/assets`, never a picture, font or logo of the game.
- `src/hooks.rs`: game functions replaced by Rust (`call_original` runs the game's own).
- `data/symbols.txt`: what we know about the game's functions and data, by address.
- Switches are command-line options after the EXE's path (`--name=value`, `--name` alone is
  1; no environment variable is read, `recomp::config::env`): `--trace-api` every import call,
  `--trace-msg` window messages, `--watch` where the game is every 2 s, `--shot=file.png`
  screenshots, `--input="5000:click@320,240 8000:Enter"` scripted input, `--record=file.txt`
  records input (in logic frames, with a savestate `file.txt.1.state` at the race's start;
  `--input=@file.txt` plays it back exactly), `--no-video`, `--window=1280x960`,
  `--count=file` calls per function, `--background` (test runs: no start window, the game's
  window on another monitor and without taking the focus).

## Known facts about the game

- The EXE: `IGN_WIN.EXE` of the US rerelease CD (MSVC, with .reloc; engine banner "Lisa 2
  Development System"). The CD image lies in `game_files/cd/` (cue + 8 tracks: track 1 data,
  2..8 music), the extracted CD in `game_files/Ignition/` (`rtools iso <track 1.bin>
  --extract`). The game runs from the CD's root folder; no installer step needed so far.
- No registry (no advapi32). The game's settings (language, graphics, keys, driver names)
  are `ign_win.btz` next to the EXE (1431 bytes, binary). Without it the game starts at the
  language selection. `Default.fil` only holds "Ignition version 6.53 initiated".
- Game resolution up to 800x600 (index [0x552fc0]); the static frame buffer 0x563db0 (0x77240
  bytes) is moved to 0xc01000 (`screen.rs`, `Game::moved_data`: every relocated address in it
  rewritten before compiling) at 0x40010000, the row table 0x49ca44 to 0x40000000, the
  renderer's limits patched (`screen.rs`): in 800x600 a race has the chosen rows (up to 2160)
  and columns for the window's aspect (Hor+, at most 5120), the HUD
  scaled by rows / 600 (`hud.rs`); menus stay as they are.
- Logic: the clock 0x412460 (QPC, ms), the time step 0x420c00 in ticks of 1/36 s. The race's
  logic runs at a fixed 36 a second with interpolated pictures in between (`frames.rs`,
  `pictures.rs`, PLAN "Learned"). Every flip is paced (F10: VSync, Max FPS).
- Renderer: DirectDraw only, a software renderer in hand-written assembly. No Glide, no D3D.
  The port has a GPU renderer for the race's 3D (`src/gpu/`, F10 page Renderer, off by
  default): the game's primitive lists drawn by OpenGL in palette indices. The HUD (its lists
  and pictures, 0x457370) goes to the GPU too and the present shows the GPU's picture; only
  what writes the frame buffer itself (iris, end board, debug text) has it read back first
  (`gpu::sync`). A missed writer is logged ("pages of the frame buffer written"). `--gpu=1` turns it on for a test run,
  `--gpu-check=<dir>` draws both and compares them.
- Code outside executable sections (`Game::code_in_data`): a decoder at 0x499abc..0x499b95
  in .data (jump table behind it), and the whole section `code` (0x64e000..0x64f597,
  flagged as writable data) with the renderer's routines.
- CD music through `mciSendStringA` ("open cdaudio", MSF positions on the whole disc), played
  from `game_files/Music` (Ogg Vorbis, taken once from the .cue in `game_files/cd`).
- Sound effects: the game mixes itself (0x467510) and writes the DirectSound primary buffer
  (SetCooperativeLevel 4, DSSCL_WRITEPRIMARY); dsound.rs gives such a primary buffer data.
- Races crashed with perspective correction on (the original's fault, its README says so):
  the affine textured triangles (type 0x11, 0x452800) write the row above the frame
  buffer, over [0x563d54] and others. Fixed first by guarded list drawers (confirmed by the
  user), now by the moved frame buffer's margin (`screen.rs`).
- Discovery uses the relocations: only words .reloc names count as pointers (text in .data
  read as 0x454d41 had made a function inside an instruction).

## Testing

- Scripted run into a race (fresh settings: move `ign_win.btz` away first and put it back
  after; it is the user's): `--input="6000:Enter 18000:Enter 22000:Enter
  25000:Enter 28000:Enter 31000:Enter 34000:Enter 37000:Enter 40000:Enter 45000:Up*25000"`
  after `target/release/rust_ignition.exe game_files/Ignition/IGN_WIN.EXE`.
- Test runs always with `--background=1` (the user keeps working on the main monitor).
- To reach a place in a race, let the user record (`RECORD`) and replay it: a hand-made
  script never gets there. A replay drifts from the recording (the more, the more the build
  changed since): F11 while recording also saves the whole game at the next logic frame
  (`rec.txt.<ms>.state`, a `checkpoint` item), the replay loads it there. Ask for F11 shortly
  before the place. Replays run with the settings they were made with (the user's
  `ign_win.btz`: copy the current file right before each run, put that copy back after it;
  never an older backup, the user changes settings between runs). Recordings belong in the scratchpad.
- Screenshots into the scratchpad (`--shot=<dir>/s{t}.png`), never into the repo.
  `--shot-after=<ms>` takes none before then and `--shot-every=<ms>` sets
  the interval (500): screenshots slow the menus and a replay goes elsewhere.
- `--sample=1`: crash reports name the guest instruction.
- `--race-log=1`: pictures a logic frame and objects mixed, every 10 s of race.
  `--picture-log=<file>`: per picture `D` time, alpha, camera x, an object's x, then its
  stages (`E` drawn, `P` its turn, `Q` handed over; the present thread's `a b c S`) and `L`
  per logic frame. Analysis scripts: what the drawn-for times do against the swaps.
- The port's settings are in `game_files/Ignition/registry.txt` (`MaxFps`, `VSync`,
  `RaceRows`, `GpuRenderer`). A replay can change them through the F10 menu: copy the file
  before a run and put it back after it, like ign_win.btz. New F10 rows go on a page of their
  own (rows added to a page move what a recording's menu keys reach).
- `rtools` needs `--code 499abc:499b95 --code 64e000:64f597` for this EXE.
- Debugging lessons: crash addresses like 0x8b8b4ce1 (repeated bytes) are pixels written
  over pointers. Find the writer by a temporary hook that compares memory before and after
  a call. Hooks on the hand-written assembly entries (0x44f0e9, 0x465bb5) broke the game;
  hook the C wrappers that call them.

## Next steps

See PLAN.md.

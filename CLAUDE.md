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
- `src/main.rs`: `Identity` (names, paths, registry key, CD) and `impl Game` (functions,
  self-modifying code, hooks, extensions).
- `src/hooks.rs`: game functions replaced by Rust (`call_original` runs the game's own).
- `data/symbols.txt`: what we know about the game's functions and data, by address.
- Switches (prefix `RUSTIGNITION_`): `TRACE_API=1` every import call, `TRACE_MSG=1` window
  messages, `WATCH=1` where the game is every 2 s, `SHOT=file.png` screenshots,
  `INPUT="5000:click@320,240 8000:Enter"` scripted input, `RECORD=file.txt` records input,
  `NO_VIDEO=1`, `WINDOW=1280x960`, `COUNT=file` calls per function.

## Known facts about the game

- The EXE: `IGN_WIN.EXE` of the US rerelease CD (MSVC, with .reloc; engine banner "Lisa 2
  Development System"). The CD image lies in `game_files/cd/` (cue + 8 tracks: track 1 data,
  2..8 music), the extracted CD in `game_files/Ignition/` (`rtools iso <track 1.bin>
  --extract`). The game runs from the CD's root folder; no installer step needed so far.
- No registry (no advapi32). Settings go into `Default.fil` next to the EXE.
- Renderer: DirectDraw only, a software renderer in hand-written assembly. No Glide, no D3D.
- Code outside executable sections (`Game::code_in_data`): a decoder at 0x499abc..0x499b95
  in .data (jump table behind it), and the whole section `code` (0x64e000..0x64f597,
  flagged as writable data) with the renderer's routines.
- CD music through `mciSendStringA` ("open cdaudio", MSF positions on the whole disc).
- Discovery uses the relocations: only words .reloc names count as pointers (text in .data
  read as 0x454d41 had made a function inside an instruction).

## Next steps

See PLAN.md.

# PLAN — Ignition

The way through: recomp_kit's docs/GUIDE.md. Tick off what is done, note what was learned.
Framework in `crates/`: copied from recomp_kit dcbbcb3 2026-11-29.

## 1. Start

- [x] EXE's SHA-256 in `VERSIONS`, `Identity` filled in (title, exe, folder, registry key)
- [x] functions found: 1123 (`rtools missing <exe> --code 499abc:499b95 --code 64e000:64f597`)
- [x] every instruction supported
- [x] imports listed (114); the only missing one was `mciSendStringA` (now in cdaudio.rs)

## 2. Window and menu

- [x] the game opens its window
- [x] language selection, intro and the attract demo race show (`RUSTIGNITION_SHOT`)
- [x] the main menu shows, races start and play (keyboard; Xbox pad is detected)
- [ ] the menu answers to mouse and keys (`RUSTIGNITION_INPUT`)

## 3. Playing

- [x] the first level starts and plays
- [x] sound, music (CD tracks from the image); videos: none seen yet
- [ ] saving and loading
- [ ] the whole game played through

## 4. Port

- [ ] setup from the CD or a CD image (`required`, `video_marker`)
- [ ] high resolution, widescreen, settings
- [ ] gamepad
- [ ] release (tag `v*`)

## Next (suggested order)

1. Done 2026-11-30: framework changes are in recomp_kit (see Learned).
2. Frame rate: the game runs unpaced (~1500 fps); fixed logic rate and pictures between
   (GUIDE 8b), or at least `frame_limit::pace` at the Flip.
3. Gamepad in races and menus, then the port's options menu (GUIDE 8f).
4. Widescreen and higher resolution for the software renderer (GUIDE 8c/8d).
5. Play the whole game through (championship, all tracks, pursue mode).

## Learned

- Sound: the game mixes itself and writes the primary buffer (SetCooperativeLevel 4,
  DSSCL_WRITEPRIMARY). dsound.rs gave the primary buffer no data; now it gets 64 KB and is
  played.
- Crash in races with perspective correction on (the original's fault, its README says so):
  the textured perspective triangles (type 0x11, 0x452800 + span code in "code") write the
  row above the static frame buffer 0x563db0, over the variables before it ([0x563d54]...).
  Fix: hooks on both list drawers (0x438030, 0x40c720) keep 800 bytes before and after the
  buffer and put them back after drawing (`hooks.rs`). A first try (x clamp of 0x450693
  lowered) was based on a misread primitive and is gone.
  Tests: lifter switches (NO_USUAL87, FLAGS_ALL, X87 cache off, NO_NEAR24) changed nothing;
  no self-modifying code; not the frame rate.
- Crash reports name the guest instruction with `RUSTIGNITION_SAMPLE=1` (`jit::guest_at`).
- Changes to the framework copy, brought into recomp_kit on 2026-11-30 (its dsound.rs
  already had DSSCL_WRITEPRIMARY from Motorhead, with a 3x gain for the game's own mix):
  - `Image::relocated`; `find_functions` and `Program::build` take only relocated words
    as pointers when the image has relocations.
  - `Image::mark_code`, `Game::code_in_data`, `rtools --code`: code in non-executable
    sections.
  - dsound.rs: DSSCL_WRITEPRIMARY gives the primary buffer data, mixed like the others.
  - The crash report adds the guest instruction when the places are kept (`SAMPLE`).
  - `mciSendStringA` in cdaudio.rs (shares `play`, `mode`, `now` with mciSendCommandA).

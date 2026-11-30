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
- [x] widescreen (Hor+, settings menu); higher than 600 rows: not yet
- [x] gamepad
- [ ] release (tag `v*`)

## Next (suggested order)

1. Done 2026-11-30: framework changes are in recomp_kit (see Learned).
2. Done 2026-11-30 (to be tried by hand): frame rate. The race's logic at a fixed 36 a
   second, pictures in between with cars, wheels and camera interpolated; F10 menu with
   VSync and Max FPS (unlimited too), every flip paced (`frames.rs`, `pictures.rs`).
   Open: on Linux the picture's save of heap and .data copies everything each time (no
   write watch there): measure, and keep only what the drawing writes if it is too slow.
   Tried by hand. Everything in the world's grid moves through the object functions (checked
   by comparing the whole grid each logic frame); the trains' jerking is fixed (see Learned).
3. Done 2026-11-30 (to be tried by hand): gamepad (`pad.rs`), whatever control the game's
   options choose (the first player always takes the keyboard's way, the pad added). Race:
   left stick or D-pad steers, RT gas, LT brake (analog), RB/LB gears, A boost, Y rear view,
   bound on the F10 page Gamepad. Menus: D-pad/stick arrows, A Enter, B Escape, Start Enter;
   in a race Start pauses.
4. Done 2026-11-30 (to be tried by hand): widescreen (`wide.rs`). In 800x600 a race is 600
   rows and 600 x the window's aspect columns (at most 1400), Hor+; F10 Display "Widescreen"
   (from the next race). Open: more than 600 rows (row table 0x49ca44 has 600 entries, the
   reciprocal table follows; 0x44f070 refuses more), objects at the wide edges popping in
   (not seen in a scripted run).
5. Play the whole game through (championship, all tracks, pursue mode).

## Learned

- Widescreen: the software renderer is general up to 1400x600 (0x44f070: a row table from
  the width); views are placed from [0x553000]/[0x563c10] (0x43e2a0); the cameras' focal
  lengths (+0x58, +0x5c, 550 at 800x600) are pixels, so a wider screen alone is Hor+. Only
  the static frame buffer was too small: `Image::move_data` rewrites every relocated address
  in 0x563daf..0x5daff0 (the game also indexes it one early) to memory the port maps; its
  margin takes the perspective triangles' stray row (the list drawer guards are gone).
  Savestates from before the move may hold pointers to the old buffer.

- Recordings (`RECORD`) count in logic frames and save the whole game at the race's start
  (`input_clock` from Motorhead): a replay goes exactly as recorded. For that the game's clock
  (0x412460, [0x4937ac]) runs in the race at exactly a logic frame a frame (`game_clock`);
  with the real clock the cars stood elsewhere from the first frame on.
- Trains (Canada): the race's frame moves them (0x4357a0) once per whole tick in [0x563bd0],
  to which it adds the ticks since the last frame from the ms clock. With 27 or 28 ms a frame
  that was 0.97 or 1.01: every ninth frame two moves, the next none, and the train jerked back
  and forth between pictures. `time_step` sets the count halfway between whole ticks before
  each frame. Never set it outright: after the countdown the race's start [0x525e48] is set
  anew, the count falls far below zero and the trains wait ~5.6 s (the original too); without
  the wait the train had passed before the player came.

- Frame rate (GUIDE 8b): the game's frame 0x4172b0 runs in a busy loop. In a race it runs
  its logic only once the time step (0x420c00) is a whole tick (1/36 s): at most 36
  pictures a second. A logic frame presents the picture drawn last (0x43e6c0 at 0x4177f3),
  then runs fixed one-tick steps, then draws (0x436990). Now `frames::time_step` waits on a
  `LogicClock` of 36 Hz (pictures meanwhile) and sets the last step's time [0x603ad0] so the
  step is exactly one tick; the early present is skipped and each drawing is shown at once.
- What the drawing reads: probed by changing one value, drawing again and comparing the
  frame buffer. The car records' doubles are not drawn at all. The renderer draws objects
  (0x2a bytes, int place +0xc.., 16-bit turns +0x18.., 4096 a turn) that the logic places
  and moves (0x446eb0, 0x446f30), and reads the camera record (doubles) directly.
- What the drawing changes: .data (put back by `Statics`) and the heap: the player's car
  record (a tyre mark ring counter +0x540, a counter +0x5f8, smoothed values +0x284/+0x290)
  and two 320x200 textures (tyre marks). The heap is put back page by page before the
  picture's present (which writes the DirectDraw surfaces on the heap).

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

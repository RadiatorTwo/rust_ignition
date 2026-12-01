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
- [x] widescreen (Hor+), resolution up to 2160 rows (settings menu); HUD scaling open
- [x] gamepad
- [x] GPU renderer for the race's 3D, switchable (F10, page Renderer)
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
4. Done 2026-11-30 (to be tried by hand): widescreen (`screen.rs`). In 800x600 a race is 600
   rows and 600 x the window's aspect columns (at most 1400), Hor+; F10 Display "Widescreen"
   (from the next race). Resolution (`screen.rs`, F10 Display): a race's rows 600..2160 or
   the window's height; columns by the aspect (at most 5120). 2560x1440: 62..70 fps, the
   game's span fillers (0x4537dc, 0x4558c0) most of it. Open: the HUD stays in pixels (tiny
   at high rows); objects at the wide edges popping in (not seen); one crash at 0x40c740
   (read at 0, attract/menu, 16 s) seen once, not again in three runs.
5. HUD scaling at high rows (next, after the user tried resolution by hand and it is
   committed). Idea: while the HUD draws, the game sees a screen of W/s x 600 (s = rows /
   600; [0x553000], [0x563c10], the view rectangles [0x552ffc] + 0x4c each), and every 2D
   draw is scaled by s into the real buffer. Found so far: race_draw 0x436990 draws per
   player 3D (0x438030) then hud_player 0x43ef30 (calls 0x456d20 sprite x15, 0x456660 x5,
   0x4407c0 x5, 0x446180, 0x43e710, 0x456cf0); then 0x43ec70, 0x438210, 0x438a60 (big:
   0x456660, 0x456cc0, 0x456d20, 0x401140/0x401190/0x4010f0), four 0x456d20 sprites, 0x4222b0.
   0x456d20 is a wrapper over [0x50ebbc] (0x4571b0), 0x456cf0 over [0x50ebb4] (0x457020);
   the wrapper table is set at 0x456e60. A primitive list carries its target buffer
   ([esi+4] -> [0x49c9f0] in 0x44f0e9), so polygon markers (0x440840) could go to another
   buffer too. Not yet looked at: what 0x456660, 0x4407c0, 0x446180 draw.
6. Done 2026-12-01 (to be tried by hand): speed at high resolution. At 2560x1440 the software
   renderer made 41..55 fps (63% in the perspective spans 0x4537dc, 14% our palette lookup,
   7% the game's copy into the back buffer). Now:
   - 8-bit frames go to the GPU as indices and palette and are looked up there, shown by the
     present thread (win32 `gl::Indexed`, `window::show_indexed`): +20%.
   - The game's copy into the back buffer (0x45c1d0) is Rust, and a whole frame is not copied
     at all: the flip shows it from the frame buffer (`ddraw::flip_from`). Software: 61..121 fps.
   - GPU renderer (`src/gpu/`, F10 page Renderer, off by default): the 3D lists drawn by
     OpenGL in palette indices and read back into the frame buffer, the HUD drawn over it by
     the software as before. 2560x1440: 390..980 fps by the place on the track.
   Open: the read back (~0.6 ms a picture, its latency) is now the largest item; places with
   much smoke make 130..200 batches a list (each blending triangle that overlaps one before
   it in its batch starts a new one). `RUSTIGNITION_GPU_CHECK`: ~3% of pixels differ (edges,
   the game's linear perspective over 16 pixels, its fixed point steps in large affine
   triangles); thin seams along some edges not looked at yet. Menus (320x200) and the HUD
   stay software. Linux not tried.
7. Play the whole game through (championship, all tracks, pursue mode).

## Learned

- GPU renderer: the lists are in screen space (24.8) and in drawing order, so no depth
  buffer. Types in a race: 0 fill (the background, often missing: the track's geometry has
  holes, the software leaves the last picture there, so the GPU's picture is never cleared
  either), 2 dot, 7 sprite, 0xf flat, 0x11/0x12 affine, 0x13 flat blended, 0x14/0x15
  perspective (z is the depth: w = z). Blending reads the destination: a copy of the picture
  per batch. The game takes a pixel's texture place at its corner: the geometry is moved by
  half a pixel (11% of pixels differed, 3% this way). The HUD's blending sprites read what is
  under them, so the picture is read back before the HUD (a key colour and compositing at the
  present made the speedometer's background green). Only the lists from race_draw's 3D
  (0x437b50, 0x437dbf) go to the GPU: the HUD's markers are lists too, drawn after the HUD.
- Depth (GPU renderer only; recomp_kit GUIDE: a depth buffer when the game has none): the
  game sorts faces by one key each (0x44bb90: [0x50dd1c], into 0x1770 buckets), so a near
  tree's lower part lay under the ground drawn after it (tree z 2084, ground 2252 at that
  pixel; the original too). Faces with a key up to 720 are perspective (0x14/0x15, z per
  corner), farther ones affine (0x11/0x12, none), and between 480 and 720 the game pulls a
  face's z toward its mean (its fade to affine: the user still saw faces fight). The builders
  copy each corner's x, y from the view's points ([0x63c5ec], 12 bytes x, y, z, count
  [[0x63c5f0] + 0x5c]), so every corner takes its point's true z (a few far triangles have
  a corner without one: the mean of the others), sprites and dots the z of the point they
  stand at. Depth test on log2 z, 1/z linear on the screen; a bias by the list's order (1%
  over a whole list) keeps the game's order at about the same depth; blend-table texels
  that leave the destination as it is (transparent) are discarded. The software renderer
  keeps the original's sorting.
  The user then saw the car vanish, under its tyre marks, its shadow flicker: a frame
  projects in several passes into the same point buffer, so at the list the car's points
  were written over (found nowhere in memory) and the car had no depth; what came after it
  passed the ground's depth over it. The points are now kept after each pass (hook
  0x449e70, `gpu::points_made`). Points nearer than [0x50ddfc] (40, behind the camera too) are
  put at that depth: a triangle with such a corner has no true depth and is drawn without.
  Flat blended triangles (0x13: shadows, tyre marks; flat objects just over the ground) are
  tested only, 0.5% nearer, and write none.
- Open: geometry near the camera at the picture's edge breaks up (user, rand.txt, a rock
  beside the road before the bridge, software renderer too). The game has no near plane
  clipping: the transforms (0x449e70 inline, 0x44a900, 0x44a3d0, 0x44ae20) project with
  z = [0x50ddfc] (view +0x88 * 4, 40) + depth, at least [0x50ddfc]; a point behind the camera
  is put at that depth, far off on its side, and its faces are drawn stretched or dropped
  (0x44bb90 drops a face with all corners beyond one edge). Its true depth is lost there.
  Plan: the camera space depth of each point kept by our own transform (or hooks around the
  game's), and faces crossing the plane clipped in the GPU renderer.
- Measuring with the replay: the test window's monitor changes between runs (2560x1440 or
  1920x1023), and the replay is not exact (its savestate does not load): compare within one
  run (`RUSTIGNITION_GPU_CHECK` draws both). A row added to an F10 page moves the rows the
  recording navigates to (the menu wraps): new settings go to a page of their own. The
  recording changes F10 settings (registry.txt): put it back after each run, like
  ign_win.btz. Screenshots are written on a thread of their own (a 9 MB PNG on the present
  thread stalled the menu and the replay went elsewhere).
- The race start's iris (0x438210) took its mask (800 wide) at x + 400 - width / 2 and its
  row by the ellipse's half width in pixels: wider than 800 it read beyond the mask's rows
  (three ellipses, rows of garbage, with and without the GPU renderer). Now in Rust with the
  mask's row and column at 800 / width (`screen::iris`), the same as the game's at 800.
  Look for more code made for 800 columns: a fixed 800 (0x320, imul by 800 as 5 * 5 * 32).
- Crash at 0x40c740 (read at 0, intro/menu): an animated backdrop's step ran before its frames
  were loaded when pictures were slow (screenshots). The step waits for them now (hooks.rs).

- Widescreen: the software renderer is general up to 1400x600 (0x44f070: a row table from
  the width); views are placed from [0x553000]/[0x563c10] (0x43e2a0); the cameras' focal
  lengths (+0x58, +0x5c, 550 at 800x600) are pixels, so a wider screen alone is Hor+. Only
  the static frame buffer was too small: `Image::move_data` rewrites every relocated address
  in 0x563daf..0x5daff0 (the game also indexes it one early) to memory the port maps; its
  margin takes the perspective triangles' stray row (the list drawer guards are gone).
  Savestates from before the move may hold pointers to the old buffer.
- Resolution: 0x44f070's limits (1400x600, the row table filled for 600) and the polygon
  edge buffers (heap, [0x63b518] 8 + 4 a row, [0x63b51c] 8 + 12 a row, allocated for 600
  at three places) are code patches; the row table 0x49ca44 is moved like the frame buffer.
  The cameras' focal lengths are scaled by rows / 600 after the race's screen setup.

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
- The car flickered and looked blurred (user, 2026-12-01): wheels turn more than an eighth of
  a turn in a logic frame at speed, and such an object was not put between frames at all,
  its place neither. The wheels jumped against the body. Now only that turn takes the
  newest value, the place is still interpolated.
- The car still looked blurred: objects' places are whole units, the camera's are not. Put
  between frames and rounded, the car stood up to half a unit off, another way each picture
  (about 8 pixels at 960 rows behind the car, at ~1000 pictures a second a smear). The game
  takes the camera's fraction into the points (0x449e70: [view] - trunc, times 4096, turned),
  so `objects_to_view` runs it per run of objects with the same fraction, the camera moved
  by it the other way. Measured with the user's recording: the car's step against the camera
  from picture to picture varied by up to 1 unit, now by ~0.01.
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
  the affine textured triangles (type 0x11, 0x452800 + span code in "code") write the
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

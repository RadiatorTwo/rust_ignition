# PLAN — Ignition

The way through: recomp_kit's docs/GUIDE.md. Tick off what is done, note what was learned.
Framework in `crates/`: copied from recomp_kit dcbbcb3 2026-11-29. Taken since (2026-12-13):
5523515, b55fe76, 7b37983, f6509f1, 55125ea, 83605eb, dab7531 (patched `crates/gilrs-core`),
09de928 (switches as command-line options), 9e41d9b. Not taken: Glide, PowerVR, MMX, Watcom.

## 1. Start

- [x] EXE's SHA-256 in `VERSIONS`, `Identity` filled in (title, exe, folder, registry key)
- [x] functions found: 1123 (`rtools missing <exe> --code 499abc:499b95 --code 64e000:64f597`)
- [x] every instruction supported
- [x] imports listed (114); the only missing one was `mciSendStringA` (now in cdaudio.rs)

## 2. Window and menu

- [x] the game opens its window
- [x] language selection, intro and the attract demo race show (`--shot`)
- [x] the main menu shows, races start and play (keyboard; Xbox pad is detected)
- [ ] the menu answers to mouse and keys (`--input`)

## 3. Playing

- [x] the first level starts and plays
- [x] sound, music (the CD's audio tracks taken once from the .cue as Ogg Vorbis into
  `game_files/Music`, recomp_kit a0e78b5); videos: none seen yet
- [ ] saving and loading
- [ ] the whole game played through

## 4. Port

- [x] setup from the CD or a CD image (`required`: the five folders, GHOSTS and the data files
  in the CD's root the EXE opens: SYS.COL, MenuBkg.dat, small.lft, the *.PIC; without them the
  game ended at once with ExitProcess(1))
- [x] widescreen (Hor+), resolution up to 2160 rows (settings menu), HUD scaled
- [x] gamepad
- [x] GPU renderer for the race's 3D, switchable (F10, page Renderer)
- [x] Effects of the GPU renderer: anti-aliasing (MSAA) and texture filtering (F10, page Effects)
- [x] launcher (`launcher/`, recomp_kit 8407eb6/221e0f2, GUIDE 8g): installs from a CD image,
  the F10 pages outside the game, backs up `ign_win.btz` and the port's files, Play. Its look
  (`launcher/src/look.rs`) after the game's menus, all drawn by itself (red pills with a white
  and black rim, yellow outlined capitals, a toy track with kerbs, a chequered flag), no picture
  or logo of the game; font Lilita One (OFL, `launcher/assets`)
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
   game's span fillers (0x4537dc, 0x4558c0) most of it. Open: objects at the wide edges popping in (not seen); one crash at 0x40c740
   (read at 0, attract/menu, 16 s) seen once, not again in three runs.
5. Done 2026-12-02 (to be tried by hand): HUD scaling at high rows (`hud.rs`, F10 page HUD,
   on by default). While a player's HUD draws (0x43ef30) its view's rectangle is divided by
   s = rows / 600; pictures and text (0x456d20) get their place times s and a transform of s
   (the game's own 16.16 matrix for turned pictures), the clip (0x456cf0) and the HUD's
   primitive lists (needle, bars: flat triangles, `hud::list` from `gpu::list`) are scaled.
   The screen's four rounded corners (0x436990) are scaled from the screen's edges. Seen at
   1080 and 1440 rows, and two players (views side by side). Open: the race's end board (0x438a60: its
   own 320x480 buffer, put into the frame buffer by the screen's height; not seen at high
   rows), the debug text (0x43ec70) stays in pixels. Once a split screen race did not get
   the chosen resolution and widescreen (2026-12-02, not seen again): each race's screen
   setup writes "race screen: WxH (window WxH)" into the log.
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
   - Effects (`src/gpu/effects.rs`, F10 page Effects, off by default; registry `GpuMsaa`,
     `GpuTextureFilter`): with either on, each batch is drawn first into a picture of colours
     (RGBA16F, multisampled, its own depth), then into the indices as before. Textures: the
     pages through the palette into an RGBA8 array with mipmaps (trilinear, anisotropic).
     Blend tables (`src/gpu/blend.rs`, 2026-12-06): per source index and channel fitted as
     add + mul * destination, drawn by dual-source blending (ONE, SRC1_COLOR) over the
     colours; textures through a table baked into two layers (add, mul) with mipmaps.
     Before, the colours took the table's index per pixel: smoke and fire were noise over the
     ground (each ground index picked another palette entry) and showed the indices' edges
     (user: bad with filtering). Sprites stay inside their rectangle in the page (no
     neighbours bled in) and blended ones are read a mip level coarser (their dithered
     pictures). Fit error: smoke ~8, fire ~20 of 255 (the fire table saturates). At the present (`gl::Layer`,
     `window::set_layer`) a pixel shows the colours where the frame still has the indices
     drawn (the HUD shows as it is). Seen in the user's replay at 2560x1440; not measured yet
     (each batch is two draws now, with a framebuffer and program switch).
   Open: the read back (~0.6 ms a picture, its latency) is now the largest item; places with
   much smoke make 130..200 batches a list (each blending triangle that overlaps one before
   it in its batch starts a new one). `--gpu-check`: ~3% of pixels differ (edges,
   the game's linear perspective over 16 pixels, its fixed point steps in large affine
   triangles); thin seams along some edges not looked at yet. Menus (320x200) and the HUD
   stay software. Linux not tried.
   2026-12-02: small objects (a wheel, a car's body, a sign: at most 25% deeper than their
   nearest point) are drawn at one depth, their nearest, so their faces keep the game's order
   (the wheels' rims had been hidden by their treads, the wheels looked still and sunk into
   the ground); a triangle belongs to an object only when its corners agree (a point of
   another object at the same place had made cars vanish, or look turned, for a frame).
   2026-12-03: profiled (replay, 800x600, GPU renderer): the game thread waited 60..65% of
   its time in the driver, most of it in the read back's glReadPixels (the GPU's 0.35..0.57 ms
   for ~320 triangles, the CPU idle meanwhile). Blending batches read the picture itself after
   a glTextureBarrier instead of a copy made for each (`gl::texture_barrier`; the copy stays
   where the driver has no barrier): a race 8.5..8.8 -> 12.1 pictures a logic frame (+40%),
   `--gpu-check` unchanged (2.0%). Still 46% of the game thread in glReadPixels
   (437 fps). Next, in this order (agreed with the user: batches first, then decide):
   a. Done 2026-12-06: fewer batches (`render.rs` `levels`). Each triangle comes after every
      earlier one it meets (insides overlap, `Drawn::meets`; a shared edge does not count:
      GL draws its pixels once): in the same draw if it does not blend and has the same depth
      state, else a level later. One barrier a level, one draw per level and depth state.
      Offline on dumped lists: bounds alone (sprites' two triangles always overlap) 80 draws,
      exact overlap 38, before 136. Replay `boost.txt` (the user's settings, MSAA 8, filter
      16): 65..420 -> 16..58 draws a list, 2.2..4.4 -> 4.0..5.5 pictures a logic frame (most
      where there is smoke). `--gpu-check` unchanged (old and new 20.4%; the 2%
      above likely before the perspective-correct drawing, e25ce0d). The race log prints batches and
      triangles a list.
   b. Done 2026-12-07 (user's choice: the HUD on the GPU, no extra latency). The race's
      picture is no longer read back (`gpu/mod.rs` `Picture`): the views' 3D drawn, then what
      goes over them gathered and drawn at the frame's end without depth: the HUD's lists
      (0x438030 to the frame buffer, not a view's), its pictures and text (0x457370 in Rust:
      the type-7 sprite record the game builds, `scene::sprite`; clip from 0x457020, per
      vertex), the line between two views (0x437ff9, the game's own loop: its pages are not
      checked). The present shows the GPU's indices and colours in the views' rectangles
      (`gl::Layer::own`; the frame buffer's upload skipped when they cover it). The HUD in
      colours exactly as the game (the table with the indices under it, palette colours, the
      nearest texel; filtered and fitted the glass of the speedometer showed other colours),
      sprites' texels kept inside their rectangle (a line of the page's next picture along the
      scaled HUD). Writers of the frame buffer itself (the iris 0x438210, the end board
      0x438a60, the debug text 0x43ec70) read the picture back first (`gpu::sync`) and the
      rest of that frame is drawn as before. The frame buffer's write watch logs a writer
      missed. Replay `boost.txt` (MSAA 8, filter 16, 2560x1440): 4.5..5.5 -> 6.4..8.3 pictures
      a logic frame; effects off 9.4..11.6. Seen: split screen, the race start (iris). Not
      seen: the end board, the pause menu, one player.
   How it was measured: replay `boost.txt` (the user's settings, a savestate at the race's
   start) with `--sample=1 --race-log=1`; old and new exe in turns,
   twice each (the race's "pictures a logic frame" is the measure; the sample's fps include
   the menus). Host addresses (`rust_ignition.exe+0x...`): a build with a link map
   (`cargo rustc --release --bin rust_ignition --target-dir target/map -- -C
   link-arg=/MAP:<file>`) profiled itself, base 0x140000000. Only the GPU renderer counts
   (the user: performance work with it on, never the software renderer).
   Seen on the way: a minimized test window (Resized 0x0) made `window_size()` fall back to
   1280x960, so the race's screen setup took that size (window.rs `SIZE`); keeping the last
   size on 0x0 did not cure all cases, discarded. Likely the split screen race of item 5.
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
- Perspective (GPU renderer, 2026-12-05): the game makes a face perspective (0x14) only with
  a key up to 720 and a material ([0x50dd28] +0x1e) below 100, 200 or 300..302; the others
  are affine even near the camera (user: the textures slid as the camera moved). Every
  textured triangle with its corners' true depths is now drawn with w = z
  (`scene::perspective`). The software renderer stays as the original.
- Geometry near the camera broke up (user, rand.txt: the rock beside the road before the
  bridge, both renderers). The transforms (0x449e70 inline, 0x44a900, 0x44a3d0, 0x44ae20)
  project at z = [0x50ddfc] (view +0x88 * 4 = 40, the camera's distance from the eye) +
  depth and put nearer points at z = 40, far off on their side: faces stretched, turned away
  or off an edge. And every builder dropped faces whose corners' z add up to 600 or less
  (lines: 400): nothing within ~200 of the eye was drawn, holes to what lay behind. Now
  (`clip.rs`) the transforms keep the true z (code patches), the builders take any depth,
  and the face dispatcher 0x44c1f0 is hooked: an object with a point nearer than 40 gets a
  mesh and points of its own (in a ring at 0x41000000) with those faces cut in camera space
  (X = (x - centre) * z) at z = 5 and at the picture's rectangle + 64 pixels. A clip
  plane at 40 itself cut the rock open. Measured with frame buffer dumps per logic frame
  (screenshots are by wall time and never match between runs): the rock's holes closed.
  Faces are records in the mesh after the vertices: type byte, point indices +4.., textured
  ones (0x11..0x17 but 0x14, 0x2c bytes) u, v per corner at +0x10, the page at +0x28; the
  builders run by type through 0x49c8e0, types without one (0x44b560) end the object. A
  builder reads the next record's type before it counts the last face off: a mesh at the
  ring's very end crashed (read at 0x41800000); each mesh has a record's room after it.
- A rock's large face was still missing (user, poly.txt: the picture behind it showed). The
  builders test a face's side with 32-bit products of its corners' places, (y1 - y0) (x2 -
  x1) + (y2 - y1) (x0 - x1): the textured ones in 1/16 pixels (`sar 4`), the flat ones
  (0x44b770, 0x44b980, 0x44cf00) in 1/256. A face reaching far off the picture overflows
  them (at 2160 rows far more often than at 600): measured 74..77 faces a pass drawn or
  dropped wrongly. `clip.rs` now also takes such faces: cut at the picture's rectangle + 64
  pixels, dropped when turned away (exact sum), halved in camera space while each product can
  reach 2^30; afterwards none wrong. The new points lie in the ring at an index from the
  object's own points (the builders take points + 12 * index in 32 bits), so an object's
  points are not copied. ~70 us a pass where the car stood at the rock (~350 faces near the
  eye, ~100 large), objects with neither are passed by after a look at their points' extent.
  The replay of poly.txt went elsewhere from ~3 s into the race on (made with the earlier
  build): the place itself not seen again; the user saw it fixed.
- A short dark flicker at a bend (user, flacker.txt, both laps): for one picture between
  logic frames a band over the top third. Found by the brightness of every picture (a picture
  15% darker than its neighbours, then that picture and the faces cut in it written out).
  Corners at the eye's plane: z is whole units (the sum shifted by 16; 0.72 kept as 1), and
  0x44a3d0 (focal length above 300, always in the port) stores x = cx + 4 * (X / z), which
  overflows 32 bits at |z| ~ 1 far off on the side. Such a corner lay anywhere, and the
  ground's large faces with it covered the picture. Now a still object's (not turned) points
  nearer than 40 are computed exactly in camera space from the camera's doubles, the object's
  place, the vertex and the matrix 0x4cdc60 (rows X, Y, depth), times 4 for 0x44a3d0; checked
  against the game's z (whole units) before use. Four replays: no such picture (before: 1..6
  a run). Turned objects (cars) still use the game's points.
- Replays: F11 while recording saves the whole game at the next logic frame (`checkpoint`
  item, `rec.txt.<ms>.state`), the replay loads it there (`input_clock::checkpoint`, called
  by `frames::time_step`). Checkpoints were sometimes missed: 166 ms without a logic frame
  (a savestate loaded, a busy computer) counted as leaving the race's loop, the time went over
  to the real one and every later item moved. The loop now reports itself
  (`input_clock::alive`, each step and picture); three replays at once loaded all.
  Open: the rear view and the replay's cameras with the clipping not looked at yet.
- Measuring with the replay: the test window's monitor changes between runs (2560x1440 or
  1920x1023), and the replay is not exact (its savestate does not load): compare within one
  run (`--gpu-check` draws both). A row added to an F10 page moves the rows the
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
- Cars spun for a frame (user, again 2026-12-05, msaa.txt: right after the start; the
  2026-12-02 entry above had not cured it). Objects' turns are tenths of a degree (0..3599,
  never more in thousands of logged poses), not 4096 a turn: a body or wheel going from 5 to
  3599 (-0.6 degrees) was put between frames as -502 of 4096, ~50 degrees there and back in
  the pictures of one logic frame. Found by the frame buffer around the player's car written
  out every picture and its main axis measured (a car turned against both neighbours), then
  the poses of that picture logged. Before: 4 of 5 replays had it; after: 0 of 4.
- The car still looked blurred: objects' places are whole units, the camera's are not. Put
  between frames and rounded, the car stood up to half a unit off, another way each picture
  (about 8 pixels at 960 rows behind the car, at ~1000 pictures a second a smear). The game
  takes the camera's fraction into the points (0x449e70: [view] - trunc, times 4096, turned),
  so `objects_to_view` runs it per run of objects with the same fraction, the camera moved
  by it the other way. Measured with the user's recording: the car's step against the camera
  from picture to picture varied by up to 1 unit, now by ~0.01.
- The race jerked now and then with effects on (user, 2026-12-06: "zuckt immer wieder mal").
  Not the interpolation: pictures came every ~5 ms, but ~14 times in 11 s of race one took
  17..28 ms, all of it in glReadPixels waiting for the GPU. Each was a glGenerateMipmap of
  the whole array of pages in colours (256 layers) because one page had changed (a tyre
  mark, a page seen for the first time). Now each layer's mipmaps are made on the CPU when
  it is uploaded (`blend::half`). Measured with the user's msaa.txt (per picture its draw,
  GPU and read back times): 14 such pictures before, 0 in two runs after, the median
  unchanged. MSAA alone and filtering alone both had them, effects off none.
- The camera twitched now and then in curves (user, 2026-12-13). The race's drawing turns the
  view by the camera's heading in tenths of a degree (+0x68, +0x70 for the rear view, 0..3600:
  450 degrees less the turn at +0x8; read at 0x436deb), which `mix_camera` took for a place:
  each time the heading passed north (3599 to 0) the step was more than `MAX_STEP` and that
  logic frame's pictures showed the newest heading at once. Now a turn like the others (the
  short way, kept in 0..3600). The user's boost.txt: 15 such frames in 71 s of race. Ruled
  out on the way (measured on the logic's own values, not the pictures'): the game's camera
  (0x43c910, once a logic frame per player) moves as smoothly as the car (speed p50 0.7%),
  and the pictures' times against their alpha err by at most 0.2 ms.
- 500 fps that did not look smooth (user, 2026-12-13, 480 Hz display, fullscreen). Measured
  with `--picture-log` (each picture's drawn-for time against its turn and its swap): with
  vsync a quarter of the pictures were shown a refresh earlier or later than drawn for. The
  pace put the turn halfway between refreshes, then chose another turn when the drawing was
  late; the present thread had two lasting states (shown 0.5 or 1.5 refreshes after the
  turn) that logic frames switched between. Now (`tween::Pacer`) each picture is drawn for a
  turn it likely makes (mean drawing time plus twice its deviation) and swapped at exactly
  that turn, turns just after a refresh. 240 Hz test display: 23% of turns off, now 0.5%.
  The user's log showed swaps on no grid at all with vsync (variable refresh: G-Sync /
  FreeSync): `gl::refresh_free` notices that, the pace then keeps to the clock alone.
  Without vsync the picture is drawn for the expected swap (now plus the mean drawing time).
  Open: the user's result on the 480 Hz variable-refresh display; a picture costs ~2 ms of
  game thread (drawing 1.3, restore 0.4), a 480 Hz refresh is 2.08 ms.
- What the drawing reads: probed by changing one value, drawing again and comparing the
  frame buffer. The car records' doubles are not drawn at all. The renderer draws objects
  (0x2a bytes, int place +0xc.., 16-bit turns +0x18.., 3600 a turn) that the logic places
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
- Crash reports name the guest instruction with `--sample=1` (`jit::guest_at`).
- Changes to the framework copy, brought into recomp_kit on 2026-11-30 (its dsound.rs
  already had DSSCL_WRITEPRIMARY from Motorhead, with a 3x gain for the game's own mix):
  - `Image::relocated`; `find_functions` and `Program::build` take only relocated words
    as pointers when the image has relocations.
  - `Image::mark_code`, `Game::code_in_data`, `rtools --code`: code in non-executable
    sections.
  - dsound.rs: DSSCL_WRITEPRIMARY gives the primary buffer data, mixed like the others.
  - The crash report adds the guest instruction when the places are kept (`SAMPLE`).
  - `mciSendStringA` in cdaudio.rs (shares `play`, `mode`, `now` with mciSendCommandA).

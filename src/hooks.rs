//! Game functions replaced by Rust functions. A hook gets the guest's registers (`Cpu`); its
//! arguments are on the guest stack above the return address (`win32::platform::arg(c, k)`).
//! `call_original(c, address)` runs the game's own function (it pops the return address
//! itself); a hook that does not call it must pop the return address (and, for stdcall, the
//! arguments) and set eax itself.
//!
//! Addresses are the reference version's (`Us(0x...)`), `.at()` gives their place in the
//! version that runs. Write what you learn about each function into data/symbols.txt.

#[allow(unused_imports)]
use recomp::rt::call_original;
use recomp::rt::{Cpu, Hook};
#[allow(unused_imports)]
use recomp::ver::Us;

/// Every hook: (address in the version that runs, function).
pub fn all() -> Vec<(u32, Hook)> {
    let table: &[(Us, Hook)] = &[
        (crate::screen::LOAD_SETTINGS, crate::screen::load_settings),
        (crate::screen::RACE_SCREEN, crate::screen::race_screen),
        (crate::screen::SET_MODE, crate::screen::set_mode),
        (crate::screen::SCREEN, crate::screen::screen),
        (crate::screen::IRIS, crate::screen::iris),
        (crate::hud::HUD_PLAYER, crate::hud::hud_player),
        (crate::hud::SPRITE, crate::hud::sprite),
        (crate::hud::SPRITE_CLIP, crate::hud::sprite_clip),
        (crate::frames::TIME_STEP, crate::frames::time_step),
        (crate::frames::GAME_CLOCK, crate::frames::game_clock),
        (crate::frames::PRESENT, crate::frames::present),
        (crate::frames::RACE_DRAW, crate::frames::race_draw),
        (crate::frames::FLIP, crate::frames::flip),
        (crate::pictures::OBJECT_PLACE, crate::pictures::object_place),
        (crate::pictures::OBJECT_MOVE, crate::pictures::object_move),
        (crate::pictures::OBJECTS_TO_VIEW, crate::pictures::objects_to_view),
        (crate::clip::FACES, crate::clip::faces),
        (crate::pad::HUMAN_CONTROL, crate::pad::human_control),
        (crate::pad::KEY_DOWN, crate::pad::key_down),
        (crate::pad::CONTROL, crate::pad::control),
        (crate::gpu::LIST_RACE, crate::gpu::list_race),
        (crate::gpu::LIST_OTHER, crate::gpu::list_other),
        (crate::gpu::PICTURE_DRAW, crate::gpu::picture_draw),
        (crate::gpu::DEBUG_TEXT, crate::gpu::debug_text),
        (crate::gpu::RESULTS, crate::gpu::results),
        (BACKDROP_STEP, backdrop_step),
        (BLIT, blit),
    ];
    table.iter().map(|&(a, h)| (a.at(), h)).collect()
}

/// A step of an animated backdrop (0x40a474 calls it as its time runs): it reads the frames
/// [0x4be630] that 0x40ca60 loads. With slow pictures (a screenshot, a stall) its time ran
/// ahead and it came before they were loaded: a read at 0 (the original's fault). Not before.
const BACKDROP_STEP: Us = Us(0x40c740);
const BACKDROP_FRAMES: Us = Us(0x4be630);

fn backdrop_step(c: &mut Cpu) {
    if win32::platform::mem().rd32(BACKDROP_FRAMES.at()) == 0 {
        c.r[recomp::rt::ESP] += 4;
        return;
    }
    call_original(c, BACKDROP_STEP.at());
}

/// A copy of a rectangle of bytes into a DirectDraw surface (cdecl: source, its pitch, x, y,
/// bytes a row, rows, the surface's record, x, y; 1 when done): the surface locked if it was
/// not, the rows copied (the game's own copy: `rep movsd` in pieces of 160 bytes, ~1.2 ms for
/// a frame of 2560x1440 as translated code), the lock as it was before.
const BLIT: Us = Us(0x45c1d0);
/// Lock (the surface's record, the state to reach: 3 locked) and unlock (the record).
const SURFACE_LOCK: Us = Us(0x45c530);
const SURFACE_UNLOCK: Us = Us(0x45c680);

fn blit(c: &mut Cpu) {
    use win32::platform::{arg, ddraw, guest_call, mem};
    let m = mem();
    let a: [u32; 9] = std::array::from_fn(|k| arg(c, k as u32));
    let surf = a[6];
    let mut ok = 0;
    'done: {
        if m.rd32(surf) == 0 {
            break 'done;
        }
        // the record: +0xc the lock's state, +0x14 the pixels and +0x18 the pitch while locked
        let state = m.rd32(surf + 0xc);
        if state == 1 && guest_call(c, SURFACE_UNLOCK.at(), &[surf]) == 0 {
            break 'done;
        }
        if (state == 0 || state == 1) && guest_call(c, SURFACE_LOCK.at(), &[surf, 3]) == 0 {
            break 'done;
        }
        let (pixels, pitch) = (m.rd32(surf + 0x14), m.rd32(surf + 0x18));
        let mut src = a[0] + a[3] * a[1] + a[2];
        let mut dst = pixels + pitch * a[8] + a[7];
        let n = a[4] as usize;
        // the whole frame into the back buffer before a flip: shown from where it is
        let whole = a[7] == 0 && a[8] == 0;
        let rows = if whole && ddraw::flip_from(dst, src, a[1], a[4], a[5]) { 0 } else { a[5] };
        // a picture of the GPU's: shown as it is, or read back to be copied
        if a[0] == crate::screen::FRAME_BUFFER {
            crate::gpu::frame_done(rows == 0);
        }
        for _ in 0..rows as i32 {
            let row = m.slice(src, n).as_ptr();
            // SAFETY: both rows lie in guest memory (they may not overlap: the frame buffer
            // and a surface)
            unsafe { std::ptr::copy(row, m.slice(dst, n).as_mut_ptr(), n) };
            src = src.wrapping_add(a[1]);
            dst = dst.wrapping_add(pitch);
        }
        if m.rd32(surf + 0xc) != state {
            if guest_call(c, SURFACE_UNLOCK.at(), &[surf]) == 0 {
                break 'done;
            }
            if state != 0 && guest_call(c, SURFACE_LOCK.at(), &[surf, state]) == 0 {
                break 'done;
            }
        }
        ok = 1;
    }
    c.r[recomp::rt::EAX] = ok;
    c.r[recomp::rt::ESP] += 4;
}

// Example: the game's frame wait, where debug commands and savestates can run.
//
// const FRAME_WAIT: Us = Us(0x406a30);
//
// fn frame_wait(c: &mut Cpu) {
//     win32::platform::savestate::frame();
//     win32::platform::cheats::run_pending(c);
//     call_original(c, FRAME_WAIT.at());
// }

#[allow(dead_code)]
fn _example(_c: &mut Cpu) {}

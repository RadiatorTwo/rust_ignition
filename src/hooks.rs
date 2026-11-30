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
        (DRAW_LIST_A, draw_list_a),
        (DRAW_LIST_B, draw_list_b),
        (crate::frames::TIME_STEP, crate::frames::time_step),
        (crate::frames::GAME_CLOCK, crate::frames::game_clock),
        (crate::frames::PRESENT, crate::frames::present),
        (crate::frames::RACE_DRAW, crate::frames::race_draw),
        (crate::frames::FLIP, crate::frames::flip),
        (crate::pictures::OBJECT_PLACE, crate::pictures::object_place),
        (crate::pictures::OBJECT_MOVE, crate::pictures::object_move),
        (crate::pad::HUMAN_CONTROL, crate::pad::human_control),
        (crate::pad::KEY_DOWN, crate::pad::key_down),
        (crate::pad::CONTROL, crate::pad::control),
    ];
    table.iter().map(|&(a, h)| (a.at(), h)).collect()
}

// ---- the software renderer writes a row outside its frame buffer -----------------------------
//
// The game draws lists of primitives (0x44f0e9, hand-written assembly) into a static frame
// buffer at 0x563db0 (0x77240 bytes, 800x600 fits). With perspective correction on, its
// textured triangles (type 0x11, 0x452800 and the span code in section "code") sometimes
// write the row above the buffer: over the game's variables right before it (the pointer at
// 0x563d54 among them). The next read through such a pointer crashes "at different times"
// in a race; the original's README blames it on perspective correction. Both callers of the
// list drawer are wrapped: the bytes around the buffer are kept and put back after drawing.
// No drawing code writes those variables (only the game loop, 0x417000..0x41b000), so
// putting them back only undoes the stray pixels.

const DRAW_LIST_A: Us = Us(0x438030);
const DRAW_LIST_B: Us = Us(0x40c720);

/// The frame buffer and the guard zones around it: a row of the widest mode (800) above,
/// and the variables after its end.
const FRAME_BUFFER: u32 = 0x563db0;
const FRAME_END: u32 = FRAME_BUFFER + 0x77240;
const GUARD: u32 = 800;

fn draw_list_a(c: &mut Cpu) {
    guarded(c, DRAW_LIST_A);
}

fn draw_list_b(c: &mut Cpu) {
    guarded(c, DRAW_LIST_B);
}

fn guarded(c: &mut Cpu, f: Us) {
    let m = win32::platform::mem();
    let (above, below) = (FRAME_BUFFER - GUARD, FRAME_END);
    let mut keep = [0u8; 2 * GUARD as usize];
    let (a, b) = keep.split_at_mut(GUARD as usize);
    a.copy_from_slice(m.slice(above, GUARD as usize));
    b.copy_from_slice(m.slice(below, GUARD as usize));
    call_original(c, f.at());
    m.slice(above, GUARD as usize).copy_from_slice(a);
    m.slice(below, GUARD as usize).copy_from_slice(b);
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

//! The gamepad as a modern racing game has it, whatever control the game's options choose.
//!
//! The game's own way: per human player and race frame `HUMAN_CONTROL` (0x420e60) reads the
//! joystick (0x441390, winmm through 0x459a20) when the player's control is a joystick, else
//! the keyboard (0x421bc0: the player's keys in its record, `KEY_DOWN` per key). Both end in
//! `CONTROL` (0x442030: gas, brake, steering -100..100, an action), the joystick also handles
//! gears with its first two buttons; boost and rear view only the keyboard reads.
//!
//! Here the first player always takes the keyboard's way (the control chosen in the game's
//! options is left out, and kept), and the first pad adds to it:
//! - the left stick steers (the game's own joystick curve), the D-pad too; the gas and brake
//!   bindings give their strength (the triggers analog). The keyboard stays: the stronger
//!   of the two counts.
//! - gear up, gear down, boost and rear view are the player's keys for them while bound
//!   controls are held.
//! - the bindings are the settings menu's Gamepad page (F10), saved with the port's settings.
//! - the game does not see the first pad as a joystick (axes and buttons at rest), so its
//!   joystick options do nothing with it.
//!
//! The menus work with the keyboard: there the D-pad (or the left stick) is the arrow keys, A
//! Enter, B Escape and Start Enter. In a race Start pauses (Escape).

use recomp::rt::{Cpu, EAX, ESP, call_original};
use recomp::ver::Us;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use win32::PadStart;
use win32::platform::options::{Bound, Row};
use win32::platform::{advapi32, dinput, mem};

/// A human player's control for a race frame (the player in `PLAYER`).
pub const HUMAN_CONTROL: Us = Us(0x420e60);
/// Whether a key is held (cdecl, its DirectInput code): 1 or 0.
pub const KEY_DOWN: Us = Us(0x456070);
/// The car's control for the frame (cdecl: gas, brake 0..100, steering -100..100, action).
pub const CONTROL: Us = Us(0x442030);
/// Where the keyboard's control goes on after `CONTROL`.
const AFTER_KEYBOARD_CONTROL: Us = Us(0x4220d3);

/// The player whose turn it is in the race frame's loop.
const PLAYER: Us = Us(0x5285c0);
/// The players' records (0x4c bytes): +8 the control (0 keyboard, 1..3 joystick), +0x18 1:
/// gas without a key, +0x1c the keys (`KEYS`).
const PLAYERS: Us = Us(0x552ffc);
const PLAYER_SIZE: u32 = 0x4c;
/// The cars' records (0x484c bytes): +0x558 above 0 while the steering is reversed.
const CARS: Us = Us(0x5daffc);
const CAR_SIZE: u32 = 0x484c;

/// The keys in a player's record, from +0x1c (0 and 1: left and right).
const GAS: u32 = 2;
const BRAKE: u32 = 3;
const GEAR_UP: u32 = 4;
const GEAR_DOWN: u32 = 5;
const BOOST: u32 = 6;
const REAR_VIEW: u32 = 7;

/// Our pad controls (`dinput::CONTROLS`).
const RT: u32 = 0;
const LT: u32 = 1;
const A: u32 = 3;
const Y: u32 = 5;
const LB: u32 = 6;
const RB: u32 = 7;
const DPAD_LEFT: u32 = 13;
const DPAD_RIGHT: u32 = 14;
/// The last control a binding can take.
const LAST: u32 = 14;

/// The stick inside this is the centre (a resting stick is rarely exactly 0).
const DEAD_ZONE: f32 = 0.08;

/// One binding of the Gamepad page: its row's name, the setting's name, the player's key it
/// is, its controls by default (bit n: our control n).
struct Bind {
    name: &'static str,
    value: &'static str,
    key: u32,
    default: u32,
}

const BINDS: [Bind; 6] = [
    Bind {
        name: "Accelerate",
        value: "PadAccelerate",
        key: GAS,
        default: 1 << RT,
    },
    Bind {
        name: "Brake",
        value: "PadBrake",
        key: BRAKE,
        default: 1 << LT,
    },
    Bind {
        name: "Gear up",
        value: "PadGearUp",
        key: GEAR_UP,
        default: 1 << RB,
    },
    Bind {
        name: "Gear down",
        value: "PadGearDown",
        key: GEAR_DOWN,
        default: 1 << LB,
    },
    Bind {
        name: "Boost",
        value: "PadBoost",
        key: BOOST,
        default: 1 << A,
    },
    Bind {
        name: "Rear view",
        value: "PadRearView",
        key: REAR_VIEW,
        default: 1 << Y,
    },
];

/// Each binding's controls (`u32::MAX`: not read from the settings yet).
static BOUND: [AtomicU32; BINDS.len()] = [const { AtomicU32::new(u32::MAX) }; BINDS.len()];

fn bound(k: usize) -> u32 {
    let v = BOUND[k].load(Ordering::Relaxed);
    if v != u32::MAX {
        return v;
    }
    let v = advapi32::value("", BINDS[k].value)
        .and_then(|(_, d)| Some(u32::from_le_bytes(d.get(..4)?.try_into().ok()?)))
        .unwrap_or(BINDS[k].default);
    BOUND[k].store(v, Ordering::Relaxed);
    v
}

fn set_bound(k: usize, v: u32) {
    BOUND[k].store(v, Ordering::Relaxed);
    advapi32::set_value("", BINDS[k].value, 4, &v.to_le_bytes());
}

/// The settings menu's Gamepad page: a row per binding (Enter, then a pad control: added;
/// Delete: none).
pub fn options() -> Vec<Row> {
    (0..BINDS.len())
        .map(|k| {
            Row::bind(
                BINDS[k].name,
                "Enter, then a pad button to add it; Delete clears",
                move || {
                    let v = bound(k);
                    let names: Vec<_> = (0..=LAST)
                        .filter(|&c| v >> c & 1 != 0)
                        .map(|c| dinput::CONTROLS[c as usize])
                        .collect();
                    if names.is_empty() {
                        "-".into()
                    } else {
                        names.join(", ")
                    }
                },
                move |b| {
                    // the pad's controls only (the keys are the game's own options)
                    if let Bound::Pad(c) = b
                        && c <= LAST
                    {
                        set_bound(k, bound(k) | 1 << c);
                    }
                },
                move || set_bound(k, 0),
            )
        })
        .collect()
}

/// How strongly the pad holds control `c` (the triggers analog).
fn strength(p: &dinput::Pad, c: u32) -> f32 {
    match c {
        RT => p.triggers[0],
        LT => p.triggers[1],
        _ => (p.buttons() >> c & 1) as f32,
    }
}

/// How strongly binding k's controls are held.
fn held(k: usize, p: &dinput::Pad) -> f32 {
    let v = bound(k);
    (0..=LAST)
        .filter(|&c| v >> c & 1 != 0)
        .map(|c| strength(p, c))
        .fold(0.0, f32::max)
}

/// The binding of key `key` (`GAS`...).
fn binding(key: u32) -> usize {
    BINDS.iter().position(|b| b.key == key).unwrap()
}

fn dead_zone(v: f32) -> f32 {
    if v.abs() <= DEAD_ZONE {
        0.0
    } else {
        v.signum() * (v.abs() - DEAD_ZONE) / (1.0 - DEAD_ZONE)
    }
}

/// The pad's steering, -100..100: the D-pad fully, else the left stick through the game's
/// joystick curve (100 (1 - cos(x pi/2)): gentle around the centre).
fn steering(p: &dinput::Pad) -> i32 {
    let dpad = strength(p, DPAD_RIGHT) - strength(p, DPAD_LEFT);
    if dpad != 0.0 {
        return (dpad * 100.0) as i32;
    }
    let x = dead_zone(p.stick[0]);
    let v = 100.0 * (1.0 - (x.abs() as f64 * std::f64::consts::FRAC_PI_2).cos());
    (x.signum() as f64 * v).round() as i32
}

/// The first player's control is being read (keyboard's way, the pad added).
static FIRST_PLAYER: AtomicBool = AtomicBool::new(false);

fn player_record() -> u32 {
    let m = mem();
    m.rd32(PLAYERS.at()) + m.rd32(PLAYER.at()) * PLAYER_SIZE
}

/// The first player always takes the keyboard's way (its control in the options is kept).
pub fn human_control(c: &mut Cpu) {
    let m = mem();
    if m.rd32(PLAYER.at()) != 0 {
        return call_original(c, HUMAN_CONTROL.at());
    }
    let rec = player_record();
    let chosen = m.rd32(rec + 8);
    m.wr32(rec + 8, 0);
    FIRST_PLAYER.store(true, Ordering::Relaxed);
    call_original(c, HUMAN_CONTROL.at());
    FIRST_PLAYER.store(false, Ordering::Relaxed);
    m.wr32(rec + 8, chosen);
}

/// A key asked for the first player: gear up, gear down, boost and rear view also held when
/// their pad bindings are.
pub fn key_down(c: &mut Cpu) {
    let m = mem();
    let code = m.rd32(c.r[ESP] + 4) as u8;
    call_original(c, KEY_DOWN.at());
    if c.r[EAX] != 0 || !FIRST_PLAYER.load(Ordering::Relaxed) {
        return;
    }
    let rec = player_record();
    let p = dinput::current_pad(0);
    for key in [GEAR_UP, GEAR_DOWN, BOOST, REAR_VIEW] {
        if m.rd8(rec + 0x1c + key) == code && held(binding(key), &p) > 0.0 {
            c.r[EAX] = 1;
            return;
        }
    }
}

fn key_held(rec: u32, key: u32) -> bool {
    let m = mem();
    let code = m.rd8(rec + 0x1c + key) as u32;
    m.rd8(Us(0x50de60).at() + code) == 1
}

/// The first player's car control from the keyboard: the pad's gas, brake and steering
/// added (the stronger counts).
pub fn control(c: &mut Cpu) {
    let m = mem();
    let sp = c.r[ESP];
    if FIRST_PLAYER.load(Ordering::Relaxed) && m.rd32(sp) == AFTER_KEYBOARD_CONTROL.at() {
        let p = dinput::current_pad(0);
        let rec = player_record();
        let (mut gas, brake, steer) = (
            m.rd32(sp + 4) as i32,
            m.rd32(sp + 8) as i32,
            m.rd32(sp + 12) as i32,
        );
        let pad_gas = (held(binding(GAS), &p) * 100.0).round() as i32;
        let pad_brake = (held(binding(BRAKE), &p) * 100.0).round() as i32;
        // gas without a key (the game's option) yields to the pad's brake as to the key's
        if m.rd32(rec + 0x18) == 1 && pad_brake > 0 && !key_held(rec, GAS) {
            gas = 0;
        }
        let mut pad_steer = steering(&p);
        let car = m.rd32(CARS.at()) + m.rd32(PLAYER.at()) * CAR_SIZE;
        if m.rd32(car + 0x558) as i32 > 0 {
            pad_steer = -pad_steer;
        }
        let steer = if pad_steer.abs() > steer.abs() {
            pad_steer
        } else {
            steer
        };
        m.wr32(sp + 4, gas.max(pad_gas) as u32);
        m.wr32(sp + 8, brake.max(pad_brake) as u32);
        m.wr32(sp + 12, steer as u32);
    }
    call_original(c, CONTROL.at());
}

/// The first pad is no joystick to the game (axes at rest); others as the framework has them.
pub fn joystick_axes(n: u32, p: &dinput::Pad) -> [f32; 6] {
    if n == 0 {
        [0.0; 6]
    } else {
        dinput::joystick_axes(p)
    }
}

/// The first pad's buttons are none to the game's joystick.
pub fn pad_buttons(n: u32, buttons: u32) -> u32 {
    if n == 0 { 0 } else { buttons }
}

/// The pad in the menus (`win32::Game::pad_keys`, numbers as in `dinput::CONTROLS`): D-pad
/// (or stick) as arrows, A Enter, B Escape; nothing in a race.
pub fn keys() -> &'static [(u32, &'static str)] {
    const MENU: [(u32, &str); 6] = [
        (11, "Up"),
        (12, "Down"),
        (13, "Left"),
        (14, "Right"),
        (3, "Enter"),
        (2, "Escape"),
    ];
    if crate::frames::in_race() { &[] } else { &MENU }
}

/// Start: Escape in a race (the pause), Enter in the menus.
pub fn start() -> PadStart {
    if crate::frames::in_race() {
        PadStart::Escape
    } else {
        PadStart::Enter
    }
}

//! Ignition recompiled to native code with recomp_kit: who the game is and where it goes beyond
//! plain Windows. The program (main.rs) runs it; the launcher (launcher/) shows its settings.

mod clip;
mod frames;
mod gpu;
mod hooks;
mod hud;
mod pad;
mod pictures;
mod screen;

use recomp::smc::SmcSpec;
use recomp::ver::{Us, Version};
use win32::{Game, Identity};

/// The versions of the game's EXE this port knows; the first is the reference version: every
/// address in this crate (hooks, symbols.txt) is one of its addresses (`Us(0x...)`).
static VERSIONS: [Version; 1] = [Version {
    // IGN_WIN.EXE of the US rerelease CD (Interplay, 1999)
    sha256: "7665e4e736bfd6c90790cedbb27e2de7e98a167374eb77933533c54ef0dc8782",
    name: "US",
    map: None,
}];

static ID: Identity = Identity {
    title: "Ignition",
    // the prefix of the debug switches (RUSTIGNITION_INPUT, RUSTIGNITION_SHOT, ...)
    env_prefix: "RUSTIGNITION",
    exe: "IGN_WIN.EXE",
    versions: &VERSIONS,
    // where the original installer put the game (GetModuleFileName answers with it)
    // TODO: check against the installer (SETUP.EXE) once known
    install_dir: r"C:\Ignition",
    // the game folder's name in game_files; the game lies in the CD's root
    folder: "Ignition",
    cd_folder: None,
    // the CD's volume label and serial, if the game checks for its CD (GetVolumeInformationA)
    cd: None,
    computer_name: "PC",
    // the EXE does not import advapi32: no registry
    registry_key: r"HKEY_LOCAL_MACHINE\Software\Unique Development Studios\Ignition",
    registry_seed: &[],
    // files and folders next to the EXE without which the game cannot start
    required: &[
        "BALTAZAR", "CARS", "FONTS", "GENERAL", "LEVELS", "GHOSTS", "FLAGGOR.PIC", "H_PAN1.PIC",
        "H_PAN2.PIC", "H_SIGNS.PIC", "MENUBKG.DAT", "N_PANGFX.PIC", "N_SIGNS.PIC", "N_SYSGFX.PIC",
        "N_SYSG_2.PIC", "POKAL.PIC", "SMALL.LFT", "SYS.COL", "S_PANGFX.PIC", "S_SIGNS.PIC",
    ],
    // other files kept in the game folder (saves, the game's own settings): its settings and
    // best times
    game_files: &["ign_win.btz"],
    // a file in the CD's video folder, if the game has videos there
    video_marker: None,
    // the game is on its CD only inside InstallShield cabinets (data1.cab): the file groups
    // not installed from them, e.g. Some(&["Uninstal Files", "AVI Files"]); None: the files
    // lie on the CD as they are
    cab_left_out: None,
    // network discovery (DirectPlay over UDP): 8 bytes of the game's own, question and answer
    net_magic: (b"GAMENET?", b"GAMENET!"),
    log_file: "rust_ignition.log",
};

pub struct MyGame;

impl Game for MyGame {
    fn identity(&self) -> &'static Identity {
        &ID
    }

    fn functions(&self, img: &recomp::image::Image) -> Vec<(u32, u32, String)> {
        // a Ghidra export, when there is one (only function boundaries: fine to commit):
        // recomp::image::load_functions(include_str!("../data/functions.json"))
        let mut code = recomp::discover::Code::new(img);
        recomp::discover::find_functions(&mut code, &[(img.entry, "entry".into())])
    }

    fn code_in_data(&self) -> Vec<(u32, u32)> {
        vec![
            // a decoder in hand-written assembly the linker put into .data; its jump table
            // follows at 0x499b95
            (Us(0x499abc).at(), Us(0x499b95).at()),
            // the section "code": the renderer's assembly, flagged as writable data only
            (Us(0x64e000).at(), Us(0x64f597).at()),
        ]
    }

    fn code_patches(&self) -> Vec<(u32, &'static [u8], &'static [u8])> {
        screen::patches().into_iter().chain(clip::patches()).collect()
    }

    fn moved_data(&self) -> Vec<(u32, u32, u32)> {
        screen::moved()
    }

    fn smc(&self) -> SmcSpec {
        // self-modifying code beyond `mov [code], x` (see `rtools smc`)
        SmcSpec::default()
    }

    fn hooks(&self) -> Vec<(u32, recomp::rt::Hook)> {
        hooks::all()
    }

    fn joystick_axes(&self, n: u32, p: &win32::platform::dinput::Pad) -> [f32; 6] {
        pad::joystick_axes(n, p)
    }

    fn pad_buttons(&self, n: u32, buttons: u32) -> u32 {
        pad::pad_buttons(n, buttons)
    }

    fn pad_keys(&self) -> &'static [(u32, &'static str)] {
        pad::keys()
    }

    fn pad_start(&self) -> win32::PadStart {
        pad::start()
    }

    fn options(&self) -> Vec<win32::platform::options::Page> {
        use win32::platform::options;
        // the port's settings menu (F10)
        vec![
            options::Page {
                title: "Display",
                rows: [
                    options::fullscreen(),
                    options::window_size(),
                    options::frame_rate_display(),
                ]
                .into_iter()
                .chain(screen::options())
                .chain(frames::options())
                .collect(),
            },
            options::Page {
                title: "Gamepad",
                rows: pad::options(),
            },
            options::Page {
                title: "Renderer",
                rows: gpu::options().into(),
            },
            options::Page {
                title: "HUD",
                rows: hud::options().into(),
            },
            options::Page {
                title: "Effects",
                rows: gpu::effects::options().into(),
            },
        ]
    }

    fn on_start(&self) {
        recomp::image::set_symbols(include_str!("../data/symbols.txt"));
        screen::on_start();
        clip::on_start();
    }
}

/// The game, for the program (main.rs) and the launcher (launcher/).
pub static GAME: MyGame = MyGame;

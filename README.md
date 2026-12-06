# Ignition in Rust

Ignition (1997) recompiled to native code: your own copy of the game's EXE is translated to
the machine code of your computer when the program starts, and Windows and DirectX are
replaced by Rust code (OpenGL, winit, cpal, gilrs). Runs on 64-bit Windows and Linux.

Built with [recomp_kit](https://github.com/RadiatorTwo/recomp_kit).

## Playing

You need the PC version of the game. Download the release, unpack it, and put your CD image
(.cue with its .bin files, or .iso) next to `rust_ignition.exe` or copy the CD into `game_files`
(see `game_files/README.txt`). Start `rust_ignition-launcher.exe` (installation, settings,
backups, Play) or `rust_ignition.exe`.

## Building

```text
cargo build --release
cargo build --release --manifest-path launcher/Cargo.toml
```

## License

MIT (the code here). The launcher's font is Lilita One by Juan Montoreano, under the SIL Open
Font License 1.1 (`launcher/assets/OFL.txt`). The game and its files belong to their owners and are not part of this
project.

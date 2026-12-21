# Doom for the Beebwright 65GZ064

This folder is the Doom port that Beebwright runs with `*DOOM`. It's id Software's Doom engine, released under the GNU General Public License v2, by way of [doomgeneric](https://github.com/ozkl/doomgeneric). This folder, and the `DOOM.ELF` built from it, are distributed under the GPL v2 (see `COPYING`); the rest of Beebwright is separate.

## How it runs

1. The engine is compiled in C for 32-bit RISC-V (RV32IM), with a small C library (`rv/libc.c`) and a Beebwright platform layer (`rv/dg_beebwright.c`). Everything outside the CPU (files, the timer, the screen, keys, sound, and music) goes through host calls (`rv/sys.h`).
2. When you type `*DOOM`, Beebwright loads `DOOM.ELF` from the disc folder and translates every RISC-V instruction into native 65GZ064 code (`src/rvgz.rs`), then runs it on the 65GZ064 with the BBC side paused.
3. The game data comes from your own WAD file in the disc folder: `DOOM.WAD`, `DOOM2.WAD`, `DOOM1.WAD` (shareware), or a Freedoom WAD. Use `*DOOM DOOM2` (or any WAD name) to choose when there's more than one.

## Building DOOM.ELF

Run `./build.sh` (needs clang and ld.lld with the RISC-V target). A prebuilt `DOOM.ELF` is in `demos/disc`.

## Files

- `engine/`: the Doom engine source from doomgeneric (GPL v2).
- `rv/`: C library, start-up code, platform layer, and linker script for the port.
- `crt/`: floating-point and 64-bit division helpers from LLVM compiler-rt (Apache 2.0 with LLVM exceptions, see `crt/LICENSE.TXT`).
- `tools/rvref.c`: a reference RISC-V interpreter with the same host calls, used to check the 65GZ064 translation frame by frame.

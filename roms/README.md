# ROM images

Beebwright needs two original Acorn ROM images to build. They're copyright Acorn (now held by its successors), so they aren't included in this repository.

Put these two files in this folder before building:

- `os12.rom` – the BBC Micro MOS 1.20 (16 KB)
- `basic2.rom` – BBC BASIC II (16 KB)

Both are in the `roms` folder of the b-em emulator's repository (stardot/b-em on GitHub), and come with most BBC Micro emulators. They're embedded into the executable at build time.

# Beebwright 1.3 – a modernised BBC Micro for Windows

Beebwright is a BBC Model B emulator (native 64-bit Windows) that runs the real Acorn MOS 1.20 and BASIC II unmodified, so existing software behaves as it did in 1982. On top of that it adds two things:

1. **An enhancement layer for existing software** – upscaled hi-res graphics, richer colour palettes, and an enhanced sound renderer, all switchable live without the program knowing.
2. **Beebwright Modern**, a sideways ROM that extends the original MOS with true-colour hi-res screen modes, a 16-voice stereo synth, 64-bit maths, and a filing system for disc images and a Windows folder.

Just run `beebwright.exe`. No installation and no DLLs are needed.

## Download

**[Download Beebwright for Windows (Beebwright.zip)](https://github.com/Tonyscodehub/Beebwright/releases/latest/download/Beebwright.zip)**

Unzip it anywhere and run `beebwright.exe`. The zip has the emulator, the `disc` folder with the demos and `DOOM.ELF`, this README, and the source. Every version is on the [Releases](https://github.com/Tonyscodehub/Beebwright/releases) page.

![Beebwright](https://raw.githubusercontent.com/Tonyscodehub/Beebwright/main/Beebwright01.png)

## Building

Beebwright is written in Rust. The Acorn MOS 1.20 and BASIC II ROM images it needs are in `roms/` – see [roms/README.md](roms/README.md).

```
cargo build --release                                            # native build (headless test runner and library)
cargo build --release --target x86_64-pc-windows-gnu --bin beebwright   # Windows executable
cargo test --release                                             # test suite
```

The Windows frontend (`beebwright.exe`) uses winit, softbuffer, and cpal. Put the exe next to a `disc` folder; the demos in `demos/disc` go there.

## Keys

| Key | Action |
|---|---|
| F12 | BREAK (Ctrl+F12 = CTRL-BREAK) |
| Alt+B | SHIFT-BREAK (boots the mounted disc) |
| Alt+O | Open a disc image (.ssd/.dsd) or BASIC text file |
| Alt+V | Paste the clipboard as typing (great for BASIC listings) |
| Alt+E | All enhancements on/off |
| Alt+G | Graphics: Original → Upscaled (sharp) → Upscaled (smooth) → CRT → Vector glow |
| Alt+P | Palette: Classic → Vivid → Soft → Custom |
| Alt+S | Sound: Original → Enhanced |
| Alt+D | Open the disc folder in Explorer |
| Alt+C | CPU: NMOS 6502 → 65GZ032 → 65GZ064 |
| Alt+W | Play Starwright |
| Alt+M | Starwright mouse flight on/off |
| Alt+R | Power-on reset |
| Alt+Enter / F11 | Fullscreen |
| Alt+H | Help overlay |
| F1–F9, F10 | BBC f1–f9, f0 |
| End | COPY |

The keyboard is mapped by character, so what's printed on your keys is what you get (for example Shift+9 gives `(` even though the BBC keyboard has it on Shift+8). You can also drag a disc image or a `.bas` text file onto the window, or pass a disc image on the command line.

## Running existing software

Drop `.ssd` or `.dsd` disc images on the window (or press Alt+O). Beebwright mounts the disc and does a SHIFT-BREAK, which honours the disc's boot option (`*LOAD`, `*RUN`, or `*EXEC !BOOT`). DFS-style commands work: `*CAT`, `*RUN`, `*LOAD`, `*SAVE`, `*INFO`, `*EX`, `*DELETE`, `*RENAME`, `*DIR`, `*DRIVE`, `*OPT 4,n`, `CHAIN`, `OPENIN`/`OPENOUT`, and the rest. Raw sector access through `OSWORD &7F` is supported, so loaders that read the disc directly work too. Saving to a disc image writes straight back to the image file. PAGE is &1900, as on a disc-equipped BBC (set `page_1900=0` in `beebwright.ini` for &0E00).

`*HOST` switches to the **disc** folder next to the exe, which works as a simple filing system: files saved from the BBC appear there, with a `.inf` file alongside holding load and exec addresses. `*DISC` switches back to the mounted image, and `*MOUNT name` mounts an image from the disc folder.

### The enhancement layer

These change how existing software looks and sounds, not what it does:

- **Upscaled (sharp)** – every BBC screen mode is rebuilt at 1280×1024 with edge-directed scaling (Scale2x), so diagonals and curves are smoothed rather than blocky. MODE 7 teletext gets rounded characters at 1280×1000.
- **Upscaled (smooth)** – as above, plus edge-aware anti-aliasing.
- **CRT** – smooth plus scanlines and a soft glow.
- **Vector glow** – smooth plus a bloom around bright lines, like a vector monitor. It suits wireframe games.
- **Palettes** – Vivid and Soft replace the eight harsh primaries with modern tones. Custom uses `custom_palette=` in `beebwright.ini` (eight hex colours: black, red, green, yellow, blue, magenta, cyan, white).
- **Enhanced sound** – the SN76489 is rendered band-limited and de-clicked, with a warmer detuned tone, stereo placement (channel 1 left, 2 right, 3 and noise centre), and a light reverb.

Screens are rendered line by line, so software that changes screen mode or palette partway down the display (split-screen games) shows correctly, and the enhancements apply to each part.

### Playing BBC Elite

Elite splits its screen: a MODE 4 space view above a MODE 5 colour dashboard. Beebwright renders this properly. Get a disc image (`.ssd`) of BBC Micro disc Elite from Ian Bell's website or elite.bbcelite.com, drop it on the window, and it boots. For the best look, press Alt+G until you reach **Vector glow**, Alt+P for **Vivid**, and Alt+S for **Enhanced** sound. Elite itself is unchanged; Beebwright only changes how it's displayed and heard. Elite is not included with Beebwright.

Programs can also set these themselves with `*ENHANCE ON`, `*ENHANCE OFF`, `*ENHANCE G n`, `*ENHANCE P n`, and `*ENHANCE S n`.

## Beebwright Modern (the MOS extensions)

`*HELP MODERN` lists everything. All of it uses the normal MOS interfaces (VDU, OSWORD, and * commands), so it works from BASIC or machine code.

### True-colour screen modes

| MODE | Resolution | Text | Graphics units |
|---|---|---|---|
| 16 | 640×480 | 80×30 | 1280×960 |
| 17 | 800×600 | 100×37 | 1600×1200 |
| 18 | 1280×720 | 80×45 | 2560×1440 |
| 19 | 1920×1080 | 120×45 | 3840×2160 |

These modes use no BBC memory (the MOS sits in MODE 7 underneath), so HIMEM stays at &7C00. Standard BASIC works as normal: `COLOUR`, `GCOL`, `MOVE`, `DRAW`, `PLOT`, `CLS`, `CLG`, `VDU 5`, `TAB`, `POS`, `VPOS`, `POINT`, windows (`VDU 24`/`28`), origin (`VDU 29`), and user-defined characters (`VDU 23`). The PLOT codes include the extended set: triangles (85), rectangles (101), parallelograms (117), flood fills (133/141), circles (149 outline, 157 filled), and ellipses (197/205).

Colour:

- 256 logical colours (`COLOUR 0`–`127`, `GCOL a,0`–`127`). 0–7 are the BBC colours, 16–231 a colour cube, and 232–255 greys.
- `VDU 19,l,16,r,g,b` sets logical colour l to any 24-bit RGB (the RISC OS convention).
- `VDU 23,128,t,r,g,b,0;0;` sets a direct 24-bit colour, where t is 0 text foreground, 1 text background, 2 graphics foreground, or 3 graphics background.
- `VDU 23,129,r1,g1,b1,r2,g2,b2,0,0` fills the graphics window with a vertical gradient.
- `OSWORD &72` reads the mode information: mode, width, height, columns, rows, and an active flag.

`MODE 0`–`7` returns to the classic display.

Not yet in modern modes: COPY-key cursor editing, and palette changes are not retrospective (they apply to what you draw next).

### Modern Synth – 16 stereo voices

- `SOUND &20vv,amplitude,pitch,duration` plays on modern voice vv (0–15) with normal BBC pitch and duration values. Notes queue per voice; adding &10 flushes the queue (e.g. `&2010`).
- `*VOICE v,wave,attack,decay,sustain,release,pan` configures a voice. wave: 0 square, 1 sine, 2 triangle, 3 saw, 4 noise, 5 pulse 25%, 6 organ, 7 FM bell. Times are in centiseconds, sustain is 0–15, and pan runs from -100 (left) to 100 (right).
- `*PLAY v MML` plays a tune in Music Macro Language: notes `A`–`G` with `#`, `+`, or `-`, lengths and dots, `R` rest, `O` octave, `<` and `>`, `L` default length, `T` tempo, and `V` volume. Example: `*PLAY 1 T140 O4 L8 CEGC>C<GEC`.
- `*HUSH` silences the synth.
- `OSWORD &70` gives direct control. The block is: voice, wave (&FF keeps the current one), volume 0–255, pan (signed byte), frequency in Hz (2 bytes), duration in cs (2 bytes, &FFFF = held), then attack, decay, sustain (0–255), and release.

The classic `SOUND` and `ENVELOPE` commands still drive the original SN76489, and both play at once.

### 64-bit maths – OSWORD &71

The block is: `op`, `a` (8 bytes, offset 1), `b` (8 bytes, offset 9), `status` (offset 17). The result goes back into `a`.

| op | Operation | op | Operation |
|---|---|---|---|
| 0–4 | add, sub, mul, signed div, signed mod | 16–19 | float add, sub, mul, div |
| 5–7 | and, or, xor | 20–27 | sqrt, sin, cos, tan, atan, exp, ln, pow |
| 8, 9 | shift left, right (by b) | 28, 29 | int→float, float→int |
| 10, 11 | negate, unsigned div | 30 | float compare (status &FF/0/1) |
| 12 | signed compare (status &FF/0/1) | 32, 33 | int / float → decimal string at offset 1 (CR-terminated) |
| 36 | sign-extend a's low 32 bits | 34, 35 | decimal string at offset 1 → int / float |

Status 1 means divide by zero and 2 means a parse error. `MATH64` in the disc folder computes 20! exactly.

## The 65GZ032 and 65GZ064 CPUs

Beebwright can swap the BBC's 6502 for Gideon Zweijtzer's **65GZ032**, a 32-bit, 6502-compatible CPU, implemented from the *65GZ032 Programmer's Reference Guide v0.11* (May 2003). It also offers a **65GZ064**, Beebwright's 64-bit extension of the same design. Switch with Alt+C or `*CPU 6502|GZ32|GZ64`. The choice is remembered.

The 65GZ runs ordinary 6502 code, so the MOS, BASIC, and existing software carry on as normal. The exception is software that relies on undocumented 6502 opcodes: those are the opcodes the 65GZ repurposes, so such software needs the 6502 setting.

What the 65GZ032 adds:

- **Eight 32-bit registers.** R0 (the "implicit" register), R1/A, R2/X, R3/Y, R4/G, R5/J, R6/SP, and R7/PC. A, X, Y, SP, and PC are the low parts of R1, R2, R3, R6, and R7.
- **The full extended instruction set.** OR, AND, EOR, ADD, ADDC, SUB, SUBC, CMP, LD, ST, MOV, MOVX, JSR, RET, TRAP, TRAPB, RETI, LCNTR, SCNTR, SFLAG, CFLAG, LMMU, SMMU, SHL, SHLC, SHR, SHRC, INC, DEC, SWAP, MIRROR, BIT, and 20-bit conditional branches (including the signed BGE, BLT, BGT, BLE, BPO, and BRA).
- **Byte, word, high-word, and long widths,** with the addressing modes `[Rn]`, `[Rn+off]`, `[Rn++]`, `[--Rn]`, `Rn`, and `#imm16`.
- **The R0 chaining mechanism.** Writing R0 makes the next instruction atomic and feeds R0's upper bits into 16-bit immediates, so `MOV.H #&1234,R0` followed by `MOV.L #&5678,R4` loads &12345678.
- **32-bit addressing, with 64 MB of extended RAM at &00010000.** The BBC's own 64K (RAM, ROMs, and I/O) stays where it is.
- **A paged MMU and TRAP vectors.**

The 65GZ064 adds 64-bit registers and four new instructions, placed in the opcode slots the spec reserves for expansion:

- `X64` prefix: the next instruction's .L becomes 64-bit. The assembler's `.Q` suffix adds the prefix for you.
- `MOVL #imm16,Rn,lane`: writes one 16-bit lane (0–3) of a register.
- `MUL`: R1 × source, with the high part of the product in R0.
- `DIV`: R1 ÷ source, with the remainder in R0.

The v0.11 spec left some details open ("not yet specified"). Beebwright settles them as follows:

- `[reg,offset]` offsets are zero-extended.
- SUB, SUBC, and CMP compute source minus destination, as the spec states. C is the adder carry (set when there's no borrow, as on the 6502).
- The TRAP table base is MMU register M1 (default &00010000), with 32 entries of 2 or 4 bytes.
- M0 is the page-table base: one 32-bit entry per 1 KB page, `physical | 1` when valid. Only addresses above 64K are remapped.

**Assembling 65GZ code.** BBC BASIC's assembler only knows the 6502, so Beebwright has its own. Put a source file in the disc folder and run `*GZASM name [org]`:

```
        ORG &2000
        MOV.H #&1234,R0        ; build a 32-bit constant via R0
        MOV.L #&5678,R4        ; R4 = &12345678
        MOV.L #100,X
.loop   ADD.L X,R5
        DEC.L X
        BNE loop               ; 20-bit GZ branch (BNE.B = 6502 branch)
        ST.L R5,[R0+&70]       ; R0 reads as 0 here -> absolute &70
        RTS                    ; plain 6502 instructions mix freely
```

Then `CALL &2000` from BASIC. The assembler accepts:

- all legal 6502 instructions, alongside the 65GZ ones;
- labels, written `.name` or `name:`;
- `name = expr`, `ORG`, `EQUB`, `EQUW`, `EQUD`, `EQUQ`, `EQUS`, and `ALIGN`;
- `&`, `$`, and `%` number prefixes;
- `ORG` addresses above 64K, so code can be placed in extended RAM.

Two more tools:

- `*GZREGS` shows all the registers.
- `OSWORD &73` copies memory between any 32-bit addresses. The block is source (4 bytes), destination (4 bytes), then length (4 bytes). It's how BASIC reads results out of extended RAM.

`CHAIN "GZTEST"` assembles and runs `GZDEMO32.asm` and `GZDEMO64.asm`, which are in the disc folder.

## Doom on the 65GZ064

Beebwright can run Doom natively on its 65GZ064 CPU. The engine is id Software's Doom source, released under the GNU GPL v2 (by way of doomgeneric). It's compiled for 32-bit RISC-V, and Beebwright translates every RISC-V instruction into 65GZ064 code when it loads, so the game genuinely runs on the 65GZ. The BBC side is paused while it plays.

**To play:**

1. Put your own Doom WAD file in the disc folder, next to `DOOM.ELF`: `DOOM.WAD` (Doom or The Ultimate Doom), `DOOM2.WAD`, `DOOM1.WAD` (the shareware episode), or a free Freedoom WAD. WAD files aren't included.
2. Type `*DOOM`. With more than one WAD in the folder, choose with `*DOOM DOOM2`, `*DOOM DOOM`, and so on.
3. Quitting from Doom's own menu returns you to the BBC (with a power-on reset).

**Keys:** the usual modern layout. W and S move forward and back, A and D strafe, the mouse or the left and right cursor keys turn, CTRL or the left mouse button fires, E, SPACE, or the right mouse button opens doors and uses switches, SHIFT runs, 1 to 7 choose weapons, TAB shows the map (`-` and `;` zoom), ESCAPE opens the menu, and RETURN selects. COPY pauses. Doom's F1 to F10 keys are the BBC's f1 to f9, plus f0 for F10. You can rebind keys in Doom's own menus; your settings are kept in `beebdoom.cfg` in the disc folder.

**Mouse:** while Doom runs, Beebwright captures the mouse. Moving it left and right turns, the left button fires, and the right button uses. Hold Alt to free the pointer. Doom's own Options menu sets the mouse sensitivity.

**Sound:** sound effects play from the WAD, and the music plays through Beebwright's own synthesiser.

**Speed:** the 65GZ064 runs the translated engine at about 150 to 190 million instructions a second on a 2.3 GHz server core, which gives 18 to 22 frames a second there. A modern desktop or gaming laptop should get close to Doom's own 35-frame cap.

**How it's checked:** a reference RISC-V interpreter runs the same engine with the same host calls, and the 65GZ064 version produces identical frames, byte for byte. A randomised test also runs 20,000 short RISC-V programs both ways and compares every register and memory byte. The port's source, build script, and checking tools are in `ports/doom` in the source.

## Starwright

Starwright is an original space trading and combat game built into Beebwright. It runs at 1280×720 in full colour, with solid, lit 3D ships and shaded procedural planets, and uses the Modern Synth for all its sound. Start it with Alt+W or `*STARWRIGHT` (`*SW` for short). ESCAPE on the title screen or while docked returns to BASIC.

- **Eight procedurally generated galaxies** of 256 systems each. Every system has its own economy, government, tech level, market, and description.
- **Trading** in 16 commodities. Prices follow each system's economy, and smuggling Stims and Weapons is profitable but illegal. A new commander starts at Pedra, a peaceful farming world. Drakoga and Selduxe, both 2.1 light years away, are industrial worlds, so carry grain, fabrics, and spirits out to them and bring processors or machinery back.
- **Combat** against pirates, Vorn raiders, and (if your record gets bad enough) the police. You have lasers (pulse, beam, or military, plus an optional rear laser), seeker missiles, and an ECM jammer. Pirate kills pay bounties.
- **Equipment:** fuel scoop (scoops cargo canisters and refuels near the sun), expanded cargo bay, docking autopilot, auxiliary energy unit, and galactic drive.
- **Station safe zone:** within about 14,000 units of a station the HUD shows *SAFE ZONE* under the condition indicator. Pirates who attack you there, or even enter it, bring a wing of three police Lancers out of the station to hunt them down. Fire on a trader, the police, or the station inside the zone and you become a fugitive, and the police come for you instead.
- **Ships:** pirates fly Hornets, Wasps, Mantises, Pikes, Barracudas, and Kestrels; traders fly Drifter Haulers, Gannet Freighters, and Tern Couriers. Every pirate and trader has its own paint job.
- **Hazards:** misjumps into witchspace ambushes, quarantined worlds that refuse docking, and running too close to the sun or a planet.
- **Saving:** your commander saves automatically every time you dock. To save or load by hand, press @ while docked to open the Disk page, then S to save or L to load. L on the title screen loads your last save. Commanders are stored in `STARWRIGHT.CMD` in the disc folder.

**Controls** default to the original BBC Micro Elite layout, and everything can be remapped.

| Control | Default key |
|---|---|
| Climb / dive | X / S |
| Roll anticlockwise / clockwise | < / > |
| Yaw left / right (stronger once you have yaw thrusters) | [ / ] |
| Speed up / slow down | SPACE / ? |
| Fire laser | A |
| Missiles | T target, M fire, U unarm. A locked target is bracketed, or shown by an arrow at the edge of the view when it's off screen, with its distance |
| ECM | E |
| Jump drive | J – each press jumps a good way across the system; hold to keep jumping. Mass locked near the station, other ships, the planet, or the sun |
| Hyperspace | H, to the destination ringed on the chart |
| Galactic hyperspace | CTRL-H |
| Docking autopilot | C |
| Pause / resume | COPY (End on a PC keyboard). While paused, CTRL+X sends your next hyperspace jump into witchspace (press again to cancel) |
| Views in flight | f0 front, f1 rear, f2 left, f3 right |
| Screens | f4 long-range chart, f5 short-range chart, f6 data on system, f7 market prices, f8 status, f9 inventory and missions |
| Docked | f0 launch, f1 buy cargo, f2 sell cargo, f3 equip ship, @ disk and controls |
| Charts | cursor keys move the crosshairs (SHIFT for speed), D distance, O reset the crosshairs |

Side views need the side pulse lasers from the shipyard before they can fire.

**Remapping.** Press K on the title screen, or @ then K when docked, to open the controls screen. Select an action with the cursor keys (or click it), press RETURN, then press the new key. Hold CTRL as you press it to make a CTRL combination. R puts back the original Elite keys. Changes are saved to `STARWRIGHT.KEYS` in the disc folder.

**Mouse.**
- **In flight**, the mouse works as a joystick: move it to pitch and roll (pull back to climb). Left button fires, right button targets and then fires a missile, the middle button targets, and the wheel sets your speed.
- **Capture:** Beebwright captures the pointer while you're flying. Hold Alt to release it, or press Alt+M to turn mouse flight on and off. Invert and sensitivity are on the controls screen.
- **On the station screens and charts**, clicking works too. The footer entries switch screens, clicking a market or shipyard row selects it and clicking again buys (right-click sells), and clicking the chart moves the crosshairs.

To dock by hand, fly straight into the lit slot on the station's front face at low speed.

**Missions.** Four original missions are offered when you dock, once you meet their conditions. Points come from kills, and stronger ships are worth more.

| Mission | Offered when | What happens | Reward |
|---|---|---|---|
| Seedship | Galaxy 1, 500 Cr, 1000 points | Deliver a terraform seed pod to a starving subsistence colony | 500 Cr |
| The Deserter | 8 jumps after leaving galaxy 1, 1500 points, 4000 Cr | Hunt Commodore Vask's stolen blue Seraph and its three Bulldog escorts | Yaw thrusters |
| The Phantom | 16 jumps after leaving galaxy 1, 2500 points | Duel an ace in a cloaked Kestrel whose missiles lock on by themselves | Missile autolock |
| Fever Cure | 24 jumps after leaving galaxy 1, 4500 points, docked at a tech 10+ Federation or Republic world | Collect three volatile compounds from three systems and bring them back; heavy damage can rupture one | 2000 Cr and inoculation (quarantined worlds then let you dock) |

The docking and title music is the opening theme of *The Blue Danube* (Johann Strauss II, 1866, public domain), played on the synth.

## Demos (in demos/disc – copy them to the disc folder next to the exe)

`*HOST` (the default with no disc mounted), then `CHAIN` one of:

- `SHOWOFF` – the showcase: a tour of modes 16–19 with gradients, a 16-million-colour wheel, a sunset, a 1920 x 1080 spirograph, shaded bars, and a finale, all to synth music (press a key to skip a scene)
- `DEMO18` – true-colour MODE 18 graphics
- `SYNTH` – the modern synth and classic SOUND together
- `MATH64` – 64-bit factorials and double-precision maths
- `CLASSIC` – a MODE 2 screen to try Alt+E, Alt+G, and Alt+P on
- `GZTEST` – the 65GZ032 and 65GZ064 in action
- `*STARWRIGHT` – the game

The plain-text listings are in `demos-text`, so you can open them with Alt+O or paste them in.

## Settings – beebwright.ini

This file is written next to the exe when you change options. Keys: `graphics` (0–4), `palette` (0–3), `sound` (0/1), `cpu` (0, 32, or 64), `custom_palette`, `page_1900` (0/1), and `disc_folder` (a path). If something goes wrong, a crash log is written as `beebwright-crash.log`.

## Not in this version

There's no 8271 floppy controller at register level (discs are handled at the DFS and OSWORD &7F level, which covers normal software but not copy protection that times the drive), no cassette, no Tube or second processor yet, and no Econet or serial.

## Credits

Acorn MOS 1.20 and BASIC II are © Acorn Computers and its successors. Beebwright distributes them on the assumption that, since popular emulators such as BeebEm distribute them, such distribution is tolerated; however, the ROMs themselves likely remain under copyright. The MOS sources are documented by J.G. Harston at mdfs.net. The 65GZ032 architecture is Gideon Zweijtzer's design; this is an independent implementation from his published programmer's reference. Everything else is original code. © 2026 Tony Johncock.

#!/bin/sh
# Build DOOM.ELF: the Doom engine for RV32IM, which Beebwright translates to 65GZ064 code at load time.
# Needs clang and ld.lld (any recent LLVM with the RISC-V target).
set -e
cd "$(dirname "$0")"
OUT=build
mkdir -p $OUT
FILES="dummy am_map doomdef doomstat dstrings d_event d_items d_iwad d_loop d_main d_mode d_net f_finale f_wipe g_game hu_lib hu_stuff info i_cdmus i_endoom i_joystick i_scale i_sound i_system i_timer memio m_argv m_bbox m_cheat m_config m_controls m_fixed m_menu m_misc m_random p_ceilng p_doors p_enemy p_floor p_inter p_lights p_map p_maputl p_mobj p_plats p_pspr p_saveg p_setup p_sight p_spec p_switch p_telept p_tick p_user r_bsp r_data r_draw r_main r_plane r_segs r_sky r_things sha1 sounds statdump st_lib st_stuff s_sound tables v_video wi_stuff w_checksum w_file w_main w_wad z_zone w_file_stdc i_input i_video doomgeneric"
CF="--target=riscv32-unknown-elf -march=rv32im -mabi=ilp32 -O2 -ffreestanding -fno-builtin -nostdinc -isystem rv/include -isystem $(clang -print-resource-dir)/include -Iengine -Irv -DNORMALUNIX -DFEATURE_SOUND -DDOOMGENERIC_RESX=320 -DDOOMGENERIC_RESY=200 -ffunction-sections -fdata-sections -fno-jump-tables -w"
for f in $FILES; do clang $CF -c engine/$f.c -o $OUT/$f.o; done
clang $CF -c rv/libc.c -o $OUT/libc.o
clang $CF -c rv/dg_beebwright.c -o $OUT/dg_beebwright.o
clang $CF -c rv/crt0.S -o $OUT/crt0.o
for f in crt/*.c; do clang $CF -Icrt -c $f -o $OUT/crt_$(basename $f .c).o; done
ld.lld -m elf32lriscv --gc-sections -T rv/link.ld $OUT/*.o -o DOOM.ELF
echo "Built DOOM.ELF"

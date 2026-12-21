/*
 * doomgeneric platform layer for Beebwright's 65GZ064.
 * Video, keyboard, timing, sound effects, and music all go through host calls (sys.h).
 * Part of the Doom port, distributed under the GNU GPL v2 like the engine.
 */
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include "doomgeneric.h"
#include "doomtype.h"
#include "i_sound.h"
#include "w_wad.h"
#include "z_zone.h"
#include "sys.h"

/* normally defined by the SDL sound code; referenced by the config system */
int use_libsamplerate = 0;
float libsamplerate_scale = 0.65f;

void DG_Init(void) {}

void DG_DrawFrame(void) {
    sys3(SYS_PRESENT, DG_ScreenBuffer, DOOMGENERIC_RESX, DOOMGENERIC_RESY);
}

void DG_SleepMs(uint32_t ms) { sys1(SYS_SLEEP, ms); }

uint32_t DG_GetTicksMs(void) { return (uint32_t)sys0(SYS_TICKS); }

/* The host keeps a queue of Doom key codes (doomkeys.h); bit 8 = pressed. */
int DG_GetKey(int *pressed, unsigned char *key) {
    int ev = sys0(SYS_GETKEY);
    if (ev < 0) return 0;
    *pressed = (ev >> 8) & 1;
    *key = (unsigned char)ev;
    return 1;
}

void DG_SetWindowTitle(const char *title) { (void)title; }

/* Mouse: buttons (bit 0 left = fire, bit 1 right = strafe, bit 2 middle = forward) and movement
   since the last call. Returns 1 when there's something to report. */
int DG_GetMouse(int *buttons, int *dx, int *dy) {
    int m[2];
    int b = sys2(SYS_MOUSE, m, 0);
    if (b < 0) return 0;
    *buttons = b;
    *dx = m[0];
    *dy = m[1];
    return 1;
}

int main(void) {
    /* the command line comes from the host (e.g. *DOOM DOOM2 gives "-iwad doom2.wad") */
    static char line[256];
    static char *argv[16];
    int argc = 0;
    argv[argc++] = "doom";
    sys2(SYS_ARGS, line, sizeof line - 1);
    for (char *p = line; *p && argc < 15;) {
        while (*p == ' ') *p++ = 0;
        if (!*p) break;
        argv[argc++] = p;
        while (*p && *p != ' ') p++;
    }
    argv[argc] = NULL;
    doomgeneric_Create(argc, argv);
    for (;;) doomgeneric_Tick();
}

/* ------------------------------------------------------------------ sound effects */
static snddevice_t sound_devices[] = { SNDDEVICE_SB, SNDDEVICE_PAS, SNDDEVICE_GUS, SNDDEVICE_WAVEBLASTER,
                                       SNDDEVICE_SOUNDCANVAS, SNDDEVICE_AWE32 };
static boolean use_prefix;

static boolean S_Init(boolean prefix) { use_prefix = prefix; return true; }
static void S_Shutdown(void) {}
static int S_GetSfxLumpNum(sfxinfo_t *sfx) {
    char name[16];
    if (sfx->link) sfx = sfx->link;
    snprintf(name, sizeof name, use_prefix ? "ds%s" : "%s", sfx->name);
    return W_GetNumForName(name);
}
static void S_Update(void) {}
static void S_UpdateParams(int ch, int vol, int sep) { sys3(SYS_SFX_UPDATE, ch, vol, sep); }
static int S_StartSound(sfxinfo_t *sfx, int ch, int vol, int sep) {
    int lump = sfx->lumpnum;
    unsigned char *data = W_CacheLumpNum(lump, PU_STATIC);
    int len = W_LumpLength(lump);
    /* DMX sound lump: format (2 bytes) = 3, rate (2), sample count (4), then 8-bit unsigned samples */
    if (len < 8 || data[0] != 3 || data[1] != 0) return -1;
    int rate = data[2] | (data[3] << 8);
    int count = data[4] | (data[5] << 8) | (data[6] << 16) | (data[7] << 24);
    if (count > len - 8) count = len - 8;
    sys6(SYS_SFX_PLAY, ch, (int)(data + 8), count, rate, vol, sep);
    return ch;
}
static void S_StopSound(int ch) { sys1(SYS_SFX_STOP, ch); }
static boolean S_IsPlaying(int ch) { return sys1(SYS_SFX_PLAYING, ch) != 0; }

sound_module_t DG_sound_module = {
    sound_devices, sizeof sound_devices / sizeof *sound_devices,
    S_Init, S_Shutdown, S_GetSfxLumpNum, S_Update, S_UpdateParams, S_StartSound, S_StopSound, S_IsPlaying,
    NULL,
};

/* ------------------------------------------------------------------ music: the MUS lump goes to the host synth */
enum { MUS_REGISTER = 0, MUS_PLAY = 1, MUS_STOP = 2, MUS_VOLUME = 3, MUS_PAUSE = 4, MUS_RESUME = 5, MUS_PLAYING = 6 };
static snddevice_t music_devices[] = { SNDDEVICE_PAS, SNDDEVICE_GUS, SNDDEVICE_WAVEBLASTER, SNDDEVICE_SOUNDCANVAS,
                                       SNDDEVICE_GENMIDI, SNDDEVICE_AWE32, SNDDEVICE_SB, SNDDEVICE_ADLIB };
static boolean M_Init(void) { return true; }
static void M_Shutdown(void) { sys2(SYS_MUSIC, MUS_STOP, 0); }
static void M_SetVolume(int v) { sys2(SYS_MUSIC, MUS_VOLUME, v); }
static void M_Pause(void) { sys2(SYS_MUSIC, MUS_PAUSE, 0); }
static void M_Resume(void) { sys2(SYS_MUSIC, MUS_RESUME, 0); }
static void *M_Register(void *data, int len) { return (void *)(intptr_t)sys3(SYS_MUSIC, MUS_REGISTER, data, len); }
static void M_UnRegister(void *h) { (void)h; }
static void M_Play(void *h, boolean loop) { sys3(SYS_MUSIC, MUS_PLAY, (int)(intptr_t)h, loop); }
static void M_Stop(void) { sys2(SYS_MUSIC, MUS_STOP, 0); }
static boolean M_IsPlaying(void) { return sys2(SYS_MUSIC, MUS_PLAYING, 0) != 0; }
static void M_Poll(void) {}

music_module_t DG_music_module = {
    music_devices, sizeof music_devices / sizeof *music_devices,
    M_Init, M_Shutdown, M_SetVolume, M_Pause, M_Resume, M_Register, M_UnRegister, M_Play, M_Stop, M_IsPlaying, M_Poll,
};

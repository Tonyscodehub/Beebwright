/*
 * Reference RV32IM interpreter for the Beebwright Doom port.
 * Runs doom.elf with the same host calls Beebwright provides, on a deterministic clock
 * (1 ms per 20,000 instructions), and saves chosen frames as PPM, so the 65GZ064
 * translation can be checked against it frame by frame.
 *
 *   rvref doom.elf wad_dir frames_out max_frames [save_every]
 */
#include <stdio.h>
#include <stdlib.h>
#include <stdint.h>
#include <string.h>

#define MEM (32u << 20)
static uint8_t *mem;
static uint32_t x[32], pc;
static uint64_t instret;
static const char *wad_dir, *out_dir;
static int frames, max_frames, save_every = 1;
static FILE *handles[64];

static inline uint32_t rd32(uint32_t a) { uint32_t v; memcpy(&v, mem + (a & (MEM - 1)), 4); return v; }
static inline void wr32(uint32_t a, uint32_t v) { memcpy(mem + (a & (MEM - 1)), &v, 4); }
static inline uint16_t rd16(uint32_t a) { uint16_t v; memcpy(&v, mem + (a & (MEM - 1)), 2); return v; }
static inline void wr16(uint32_t a, uint16_t v) { memcpy(mem + (a & (MEM - 1)), &v, 2); }

static uint64_t vms;
/* lockstep clock: time only passes when the program sleeps (matches Beebwright's test mode) */
static uint32_t ticks(void) { return (uint32_t)vms; }

static void host_path(char *out, size_t n, uint32_t p) {
    const char *name = (const char *)mem + p;
    const char *slash = strrchr(name, '/');
    if (slash) name = slash + 1;
    snprintf(out, n, "%s/%s", wad_dir, name);
}

static FILE *regdump; static int sysno, trace_from = -1; static FILE *tracef; static long traced;
static uint32_t syscall(void) {
    if (regdump) { fwrite(&pc, 4, 1, regdump); fwrite(x, 4, 32, regdump); }
    sysno++;
    uint32_t n = x[17], a = x[10], b = x[11], c = x[12];
    switch (n) {
    case 1: fprintf(stderr, "[exit %d] after %llu instructions\n", (int)a, (unsigned long long)instret); exit(0);
    case 2: fwrite(mem + b, 1, c, stderr); return c;
    case 3: {
        char path[512]; host_path(path, sizeof path, a);
        const char *mode = (b & 1) ? ((b & 4) ? "w+b" : "wb") : (b & 2) ? "ab" : "rb";
        FILE *f = fopen(path, mode);
        if (!f) return (uint32_t)-1;
        for (int i = 3; i < 64; i++) if (!handles[i]) { handles[i] = f; return i; }
        fclose(f); return (uint32_t)-1;
    }
    case 4: return handles[a] ? (uint32_t)fread(mem + b, 1, c, handles[a]) : (uint32_t)-1;
    case 5: return handles[a] ? (uint32_t)fwrite(mem + b, 1, c, handles[a]) : (uint32_t)-1;
    case 6: if (!handles[a] || fseek(handles[a], (int32_t)b, c)) return (uint32_t)-1; return (uint32_t)ftell(handles[a]);
    case 7: if (handles[a]) fclose(handles[a]); handles[a] = NULL; return 0;
    case 8: return ticks();
    case 9: {
        frames++;
        if (frames % save_every == 0) {
            char path[512]; snprintf(path, sizeof path, "%s/f%05d.ppm", out_dir, frames);
            FILE *f = fopen(path, "wb");
            fprintf(f, "P6 %u %u 255\n", b, c);
            for (uint32_t i = 0; i < b * c; i++) {
                uint32_t p = rd32(a + i * 4);
                uint8_t px[3] = { (uint8_t)(p >> 16), (uint8_t)(p >> 8), (uint8_t)p };
                fwrite(px, 1, 3, f);
            }
            fclose(f);
        }
        if (frames >= max_frames) { fprintf(stderr, "[%d frames, %llu instructions, tick %u]\n", frames, (unsigned long long)instret, ticks()); exit(0); }
        return 0;
    }
    case 10: return (uint32_t)-1;              /* no keys: attract-mode demos */
    case 11: vms += a ? a : 1; return 0;
    case 12: case 13: case 15: case 16: case 17: return 0;
    case 14: return 0;
    case 18: return b == 0 ? 1 : 0;              /* music: register returns handle 1 */
    }
    fprintf(stderr, "unknown syscall %u\n", n);
    return (uint32_t)-1;
}

int main(int argc, char **argv) {
    if (argc < 5) { fprintf(stderr, "usage: rvref doom.elf wad_dir out_dir max_frames [save_every]\n"); return 1; }
    wad_dir = argv[2]; out_dir = argv[3]; max_frames = atoi(argv[4]);
    if (argc > 5) save_every = atoi(argv[5]);
    mem = calloc(MEM, 1);
    if (getenv("REGDUMP")) regdump = fopen(getenv("REGDUMP"), "wb");
    if (getenv("TRACE_FROM")) { trace_from = atoi(getenv("TRACE_FROM")); tracef = fopen("/tmp/ref_trace.txt", "w"); }
    FILE *f = fopen(argv[1], "rb");
    fseek(f, 0, SEEK_END); long n = ftell(f); fseek(f, 0, SEEK_SET);
    uint8_t *elf = malloc(n); fread(elf, 1, n, f); fclose(f);
    uint32_t phoff, entry; uint16_t phnum, phentsize;
    memcpy(&entry, elf + 24, 4); memcpy(&phoff, elf + 28, 4); memcpy(&phentsize, elf + 42, 2); memcpy(&phnum, elf + 44, 2);
    for (int i = 0; i < phnum; i++) {
        uint8_t *ph = elf + phoff + i * phentsize;
        uint32_t type, off, vaddr, filesz;
        memcpy(&type, ph, 4); memcpy(&off, ph + 4, 4); memcpy(&vaddr, ph + 8, 4); memcpy(&filesz, ph + 16, 4);
        if (type == 1) memcpy(mem + vaddr, elf + off, filesz);
    }
    pc = entry;
    for (;;) {
        if (tracef && sysno >= trace_from && traced < 3000) { fprintf(tracef, "%08x\n", pc); traced++; }
        uint32_t in = rd32(pc), npc = pc + 4;
        uint32_t op = in & 0x7F, rd = (in >> 7) & 31, f3 = (in >> 12) & 7, r1 = (in >> 15) & 31, r2 = (in >> 20) & 31, f7 = in >> 25;
        int32_t ii = (int32_t)in >> 20;
        int32_t si = ((int32_t)(in & 0xFE000000) >> 20) | ((in >> 7) & 31);
        int32_t bi = ((int32_t)(in & 0x80000000) >> 19) | ((in & 0x80) << 4) | ((in >> 20) & 0x7E0) | ((in >> 7) & 0x1E);
        int32_t ji = ((int32_t)(in & 0x80000000) >> 11) | (in & 0xFF000) | ((in >> 9) & 0x800) | ((in >> 20) & 0x7FE);
        uint32_t a = x[r1], b = x[r2], v = 0;
        int wr = 1;
        switch (op) {
        case 0x37: v = in & 0xFFFFF000; break;
        case 0x17: v = pc + (in & 0xFFFFF000); break;
        case 0x6F: v = pc + 4; npc = pc + ji; break;
        case 0x67: v = pc + 4; npc = (a + ii) & ~1u; break;
        case 0x63: {
            int t = 0;
            switch (f3) { case 0: t = a == b; break; case 1: t = a != b; break; case 4: t = (int32_t)a < (int32_t)b; break;
                case 5: t = (int32_t)a >= (int32_t)b; break; case 6: t = a < b; break; case 7: t = a >= b; break; }
            if (t) npc = pc + bi;
            wr = 0; break;
        }
        case 0x03: {
            uint32_t ad = a + ii;
            switch (f3) { case 0: v = (int8_t)mem[ad & (MEM - 1)]; break; case 1: v = (int16_t)rd16(ad); break; case 2: v = rd32(ad); break;
                case 4: v = mem[ad & (MEM - 1)]; break; case 5: v = rd16(ad); break; }
            break;
        }
        case 0x23: {
            uint32_t ad = a + si;
            switch (f3) { case 0: mem[ad & (MEM - 1)] = (uint8_t)b; break; case 1: wr16(ad, (uint16_t)b); break; case 2: wr32(ad, b); break; }
            wr = 0; break;
        }
        case 0x13:
            switch (f3) {
            case 0: v = a + ii; break; case 2: v = (int32_t)a < ii; break; case 3: v = a < (uint32_t)ii; break;
            case 4: v = a ^ ii; break; case 6: v = a | ii; break; case 7: v = a & ii; break;
            case 1: v = a << (ii & 31); break;
            case 5: v = (in & 0x40000000) ? (uint32_t)((int32_t)a >> (ii & 31)) : a >> (ii & 31); break;
            }
            break;
        case 0x33:
            if (f7 == 1) {
                switch (f3) {
                case 0: v = a * b; break;
                case 1: v = (uint32_t)(((int64_t)(int32_t)a * (int32_t)b) >> 32); break;
                case 2: v = (uint32_t)(((int64_t)(int32_t)a * (uint64_t)b) >> 32); break;
                case 3: v = (uint32_t)(((uint64_t)a * b) >> 32); break;
                case 4: v = b == 0 ? 0xFFFFFFFF : ((int32_t)a == INT32_MIN && (int32_t)b == -1) ? a : (uint32_t)((int32_t)a / (int32_t)b); break;
                case 5: v = b == 0 ? 0xFFFFFFFF : a / b; break;
                case 6: v = b == 0 ? a : ((int32_t)a == INT32_MIN && (int32_t)b == -1) ? 0 : (uint32_t)((int32_t)a % (int32_t)b); break;
                case 7: v = b == 0 ? a : a % b; break;
                }
            } else {
                switch (f3) {
                case 0: v = f7 ? a - b : a + b; break; case 1: v = a << (b & 31); break;
                case 2: v = (int32_t)a < (int32_t)b; break; case 3: v = a < b; break; case 4: v = a ^ b; break;
                case 5: v = f7 ? (uint32_t)((int32_t)a >> (b & 31)) : a >> (b & 31); break;
                case 6: v = a | b; break; case 7: v = a & b; break;
                }
            }
            break;
        case 0x0F: wr = 0; break;
        case 0x73: x[10] = syscall(); wr = 0; break;
        default: fprintf(stderr, "bad instruction %08x at %08x\n", in, pc); return 1;
        }
        if (wr && rd) x[rd] = v;
        pc = npc;
        instret++;
    }
}

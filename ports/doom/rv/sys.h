/* Beebwright host calls for Doom on the 65GZ064. a7 = call number, a0-a5 = arguments. */
#pragma once
enum {
    SYS_EXIT = 1, SYS_WRITE = 2, SYS_OPEN = 3, SYS_READ = 4, SYS_FWRITE = 5, SYS_SEEK = 6, SYS_CLOSE = 7,
    SYS_TICKS = 8, SYS_PRESENT = 9, SYS_GETKEY = 10, SYS_SLEEP = 11, SYS_SFX_PLAY = 12, SYS_SFX_STOP = 13,
    SYS_SFX_PLAYING = 14, SYS_REMOVE = 15, SYS_RENAME = 16, SYS_SFX_UPDATE = 17, SYS_MUSIC = 18, SYS_ARGS = 19, SYS_MOUSE = 20,
};
static inline int sys6(int n, int a, int b, int c, int d, int e, int f) {
    register int a0 asm("a0") = a, a1 asm("a1") = b, a2 asm("a2") = c, a3 asm("a3") = d, a4 asm("a4") = e, a5 asm("a5") = f;
    register int a7 asm("a7") = n;
    asm volatile("ecall" : "+r"(a0) : "r"(a1), "r"(a2), "r"(a3), "r"(a4), "r"(a5), "r"(a7) : "memory");
    return a0;
}
#define sys0(n) sys6(n, 0, 0, 0, 0, 0, 0)
#define sys1(n, a) sys6(n, (int)(a), 0, 0, 0, 0, 0)
#define sys2(n, a, b) sys6(n, (int)(a), (int)(b), 0, 0, 0, 0)
#define sys3(n, a, b, c) sys6(n, (int)(a), (int)(b), (int)(c), 0, 0, 0)

/*
 * Minimal C library for Doom on the Beebwright 65GZ064.
 * Everything that touches the outside world goes through a host call (sys.h).
 */
#include <stddef.h>
#include <stdint.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <ctype.h>
#include <errno.h>
#include <sys/stat.h>
#include <sys/time.h>
#include <time.h>
#include "sys.h"

int errno;

/* ------------------------------------------------------------------ memory */
extern char __heap_start[], __heap_end[];
static char *heap_ptr = __heap_start;

typedef struct block { size_t size; struct block *next; } block;
static block *free_list;

void *malloc(size_t n) {
    n = (n + 15) & ~(size_t)15;
    /* first fit from the free list */
    block **pp = &free_list;
    while (*pp) {
        block *b = *pp;
        if (b->size >= n) {
            *pp = b->next;
            return (char *)b + 16;
        }
        pp = &b->next;
    }
    if (heap_ptr + n + 16 > __heap_end) return NULL;
    block *b = (block *)heap_ptr;
    b->size = n;
    heap_ptr += n + 16;
    return (char *)b + 16;
}
void free(void *p) {
    if (!p) return;
    block *b = (block *)((char *)p - 16);
    b->next = free_list;
    free_list = b;
}
void *calloc(size_t n, size_t s) {
    void *p = malloc(n * s);
    if (p) memset(p, 0, n * s);
    return p;
}
void *realloc(void *p, size_t n) {
    if (!p) return malloc(n);
    block *b = (block *)((char *)p - 16);
    if (b->size >= n) return p;
    void *q = malloc(n);
    if (q) { memcpy(q, p, b->size); free(p); }
    return q;
}

/* ------------------------------------------------------------------ strings */
void *memcpy(void *d, const void *s, size_t n) {
    char *dd = d; const char *ss = s;
    if ((((uintptr_t)dd | (uintptr_t)ss) & 3) == 0) {
        while (n >= 4) { *(uint32_t *)dd = *(const uint32_t *)ss; dd += 4; ss += 4; n -= 4; }
    }
    while (n--) *dd++ = *ss++;
    return d;
}
void *memmove(void *d, const void *s, size_t n) {
    char *dd = d; const char *ss = s;
    if (dd < ss) return memcpy(d, s, n);
    dd += n; ss += n;
    while (n--) *--dd = *--ss;
    return d;
}
void *memset(void *d, int c, size_t n) {
    unsigned char *p = d;
    if (((uintptr_t)p & 3) == 0) {
        uint32_t w = (unsigned char)c * 0x01010101u;
        while (n >= 4) { *(uint32_t *)p = w; p += 4; n -= 4; }
    }
    while (n--) *p++ = (unsigned char)c;
    return d;
}
int memcmp(const void *a, const void *b, size_t n) {
    const unsigned char *x = a, *y = b;
    for (; n; n--, x++, y++) if (*x != *y) return *x - *y;
    return 0;
}
void *memchr(const void *s, int c, size_t n) {
    const unsigned char *p = s;
    for (; n; n--, p++) if (*p == (unsigned char)c) return (void *)p;
    return NULL;
}
size_t strlen(const char *s) { const char *p = s; while (*p) p++; return p - s; }
size_t strnlen(const char *s, size_t n) { size_t i = 0; while (i < n && s[i]) i++; return i; }
char *strcpy(char *d, const char *s) { char *r = d; while ((*d++ = *s++)); return r; }
char *strncpy(char *d, const char *s, size_t n) {
    size_t i = 0;
    for (; i < n && s[i]; i++) d[i] = s[i];
    for (; i < n; i++) d[i] = 0;
    return d;
}
char *strcat(char *d, const char *s) { strcpy(d + strlen(d), s); return d; }
char *strncat(char *d, const char *s, size_t n) {
    char *e = d + strlen(d);
    while (n-- && *s) *e++ = *s++;
    *e = 0;
    return d;
}
int strcmp(const char *a, const char *b) {
    while (*a && *a == *b) a++, b++;
    return (unsigned char)*a - (unsigned char)*b;
}
int strncmp(const char *a, const char *b, size_t n) {
    for (; n; n--, a++, b++) {
        if (*a != *b) return (unsigned char)*a - (unsigned char)*b;
        if (!*a) return 0;
    }
    return 0;
}
int toupper(int c) { return (c >= 'a' && c <= 'z') ? c - 32 : c; }
int tolower(int c) { return (c >= 'A' && c <= 'Z') ? c + 32 : c; }
int strcasecmp(const char *a, const char *b) {
    while (*a && tolower(*a) == tolower(*b)) a++, b++;
    return tolower((unsigned char)*a) - tolower((unsigned char)*b);
}
int strncasecmp(const char *a, const char *b, size_t n) {
    for (; n; n--, a++, b++) {
        int x = tolower((unsigned char)*a), y = tolower((unsigned char)*b);
        if (x != y) return x - y;
        if (!x) return 0;
    }
    return 0;
}
char *strchr(const char *s, int c) {
    for (;; s++) { if (*s == (char)c) return (char *)s; if (!*s) return NULL; }
}
char *strrchr(const char *s, int c) {
    const char *r = NULL;
    for (;; s++) { if (*s == (char)c) r = s; if (!*s) return (char *)r; }
}
char *strstr(const char *h, const char *n) {
    size_t l = strlen(n);
    if (!l) return (char *)h;
    for (; *h; h++) if (!strncmp(h, n, l)) return (char *)h;
    return NULL;
}
char *strdup(const char *s) { char *d = malloc(strlen(s) + 1); if (d) strcpy(d, s); return d; }
char *strerror(int e) { (void)e; return "error"; }
size_t strspn(const char *s, const char *a) { size_t i = 0; while (s[i] && strchr(a, s[i])) i++; return i; }
size_t strcspn(const char *s, const char *r) { size_t i = 0; while (s[i] && !strchr(r, s[i])) i++; return i; }
char *strpbrk(const char *s, const char *a) { s += strcspn(s, a); return *s ? (char *)s : NULL; }
char *strtok(char *s, const char *d) {
    static char *save;
    if (s) save = s;
    if (!save) return NULL;
    save += strspn(save, d);
    if (!*save) return save = NULL;
    char *t = save;
    save += strcspn(save, d);
    if (*save) *save++ = 0; else save = NULL;
    return t;
}

int isalpha(int c) { return (c | 32) >= 'a' && (c | 32) <= 'z'; }
int isdigit(int c) { return c >= '0' && c <= '9'; }
int isalnum(int c) { return isalpha(c) || isdigit(c); }
int isspace(int c) { return c == ' ' || (c >= 9 && c <= 13); }
int isupper(int c) { return c >= 'A' && c <= 'Z'; }
int islower(int c) { return c >= 'a' && c <= 'z'; }
int isprint(int c) { return c >= 32 && c < 127; }
int isgraph(int c) { return c > 32 && c < 127; }
int ispunct(int c) { return isgraph(c) && !isalnum(c); }
int isxdigit(int c) { return isdigit(c) || ((c | 32) >= 'a' && (c | 32) <= 'f'); }
int iscntrl(int c) { return c < 32 || c == 127; }

int abs(int x) { return x < 0 ? -x : x; }
long labs(long x) { return x < 0 ? -x : x; }

unsigned long strtoul(const char *s, char **end, int base) {
    while (isspace((unsigned char)*s)) s++;
    if ((base == 0 || base == 16) && s[0] == '0' && (s[1] | 32) == 'x') { s += 2; base = 16; }
    else if (base == 0 && s[0] == '0') base = 8;
    else if (base == 0) base = 10;
    unsigned long v = 0;
    for (;; s++) {
        int c = (unsigned char)*s, d;
        if (isdigit(c)) d = c - '0';
        else if (isalpha(c)) d = (c | 32) - 'a' + 10;
        else break;
        if (d >= base) break;
        v = v * base + d;
    }
    if (end) *end = (char *)s;
    return v;
}
long strtol(const char *s, char **end, int base) {
    while (isspace((unsigned char)*s)) s++;
    int neg = 0;
    if (*s == '-') { neg = 1; s++; } else if (*s == '+') s++;
    long v = (long)strtoul(s, end, base);
    return neg ? -v : v;
}
int atoi(const char *s) { return (int)strtol(s, NULL, 10); }
long atol(const char *s) { return strtol(s, NULL, 10); }
double strtod(const char *s, char **end) { return (double)strtol(s, end, 10); }
double atof(const char *s) { return strtod(s, NULL); }

static unsigned rand_state = 1;
int rand(void) { rand_state = rand_state * 1103515245 + 12345; return (rand_state >> 16) & RAND_MAX; }
void srand(unsigned s) { rand_state = s; }

void qsort(void *base, size_t n, size_t sz, int (*cmp)(const void *, const void *)) {
    /* insertion sort: Doom only sorts small lists */
    char *b = base, tmp[64];
    for (size_t i = 1; i < n; i++) {
        for (size_t j = i; j > 0 && cmp(b + (j - 1) * sz, b + j * sz) > 0; j--) {
            for (size_t k = 0; k < sz; k += sizeof tmp) {
                size_t c = sz - k < sizeof tmp ? sz - k : sizeof tmp;
                memcpy(tmp, b + (j - 1) * sz + k, c);
                memcpy(b + (j - 1) * sz + k, b + j * sz + k, c);
                memcpy(b + j * sz + k, tmp, c);
            }
        }
    }
}

char *getenv(const char *name) { (void)name; return NULL; }
int system(const char *cmd) { (void)cmd; return -1; }
int atexit(void (*f)(void)) { (void)f; return 0; }
void exit(int code) { sys1(SYS_EXIT, code); for (;;) {} }
void abort(void) { exit(1); }
void __assert_fail(const char *e, const char *f, int l) { fprintf(stderr, "assert %s at %s:%d\n", e, f, l); exit(1); }

/* ------------------------------------------------------------------ files */
struct FILE { int handle; int eof; int unget; };
static FILE std_files[3] = { { 0, 0, -1 }, { 1, 0, -1 }, { 2, 0, -1 } };
FILE *stdin = &std_files[0], *stdout = &std_files[1], *stderr = &std_files[2];

FILE *fopen(const char *path, const char *mode) {
    int write = strchr(mode, 'w') != NULL, append = strchr(mode, 'a') != NULL, plus = strchr(mode, '+') != NULL;
    int h = sys2(SYS_OPEN, path, (write ? 1 : 0) | (append ? 2 : 0) | (plus ? 4 : 0));
    if (h < 0) { errno = ENOENT; return NULL; }
    FILE *f = malloc(sizeof(FILE));
    f->handle = h; f->eof = 0; f->unget = -1;
    return f;
}
int fclose(FILE *f) { if (!f || f->handle < 3) return 0; sys1(SYS_CLOSE, f->handle); free(f); return 0; }
size_t fread(void *p, size_t s, size_t n, FILE *f) {
    if (!s || !n) return 0;
    int got = sys3(SYS_READ, f->handle, p, s * n);
    if (got < (int)(s * n)) f->eof = 1;
    return got < 0 ? 0 : (size_t)got / s;
}
size_t fwrite(const void *p, size_t s, size_t n, FILE *f) {
    if (!s || !n) return 0;
    if (f->handle < 3) { sys3(SYS_WRITE, f->handle, p, s * n); return n; }
    int put = sys3(SYS_FWRITE, f->handle, p, s * n);
    return put < 0 ? 0 : (size_t)put / s;
}
int fseek(FILE *f, long off, int whence) { f->eof = 0; f->unget = -1; return sys3(SYS_SEEK, f->handle, off, whence) < 0 ? -1 : 0; }
long ftell(FILE *f) { return sys3(SYS_SEEK, f->handle, 0, SEEK_CUR); }
int feof(FILE *f) { return f->eof; }
int fflush(FILE *f) { (void)f; return 0; }
void setbuf(FILE *f, char *b) { (void)f; (void)b; }
int setvbuf(FILE *f, char *b, int m, size_t s) { (void)f; (void)b; (void)m; (void)s; return 0; }
int fgetc(FILE *f) {
    if (f->unget >= 0) { int c = f->unget; f->unget = -1; return c; }
    unsigned char c;
    return fread(&c, 1, 1, f) == 1 ? c : EOF;
}
int getc(FILE *f) { return fgetc(f); }
int ungetc(int c, FILE *f) { f->unget = c; f->eof = 0; return c; }
char *fgets(char *s, int n, FILE *f) {
    int i = 0;
    while (i < n - 1) {
        int c = fgetc(f);
        if (c == EOF) break;
        s[i++] = (char)c;
        if (c == '\n') break;
    }
    if (!i) return NULL;
    s[i] = 0;
    return s;
}
int fputc(int c, FILE *f) { char ch = (char)c; fwrite(&ch, 1, 1, f); return c; }
int fputs(const char *s, FILE *f) { fwrite(s, 1, strlen(s), f); return 0; }
int puts(const char *s) { fputs(s, stdout); fputc('\n', stdout); return 0; }
int putchar(int c) { return fputc(c, stdout); }
int remove(const char *p) { return sys1(SYS_REMOVE, p); }
int rename(const char *a, const char *b) { return sys2(SYS_RENAME, a, b); }
int unlink(const char *p) { return remove(p); }
int mkdir(const char *p, mode_t m) { (void)p; (void)m; return 0; }
int stat(const char *p, struct stat *st) {
    FILE *f = fopen(p, "rb");
    if (!f) return -1;
    fseek(f, 0, SEEK_END);
    st->st_size = ftell(f);
    st->st_mode = 0100000;
    fclose(f);
    return 0;
}
int access(const char *p, int m) { (void)m; struct stat s; return stat(p, &s); }
int usleep(unsigned us) { sys1(SYS_SLEEP, us / 1000); return 0; }
int gettimeofday(struct timeval *tv, void *tz) {
    (void)tz;
    unsigned ms = (unsigned)sys0(SYS_TICKS);
    tv->tv_sec = ms / 1000; tv->tv_usec = (ms % 1000) * 1000;
    return 0;
}
time_t time(time_t *t) { time_t v = (unsigned)sys0(SYS_TICKS) / 1000; if (t) *t = v; return v; }

/* ------------------------------------------------------------------ printf */
typedef struct { char *buf; size_t cap, len; } out_t;
static void out_c(out_t *o, char c) { if (o->len + 1 < o->cap) o->buf[o->len] = c; o->len++; }

int vsnprintf(char *buf, size_t cap, const char *fmt, va_list ap) {
    out_t o = { buf, cap, 0 };
    for (; *fmt; fmt++) {
        if (*fmt != '%') { out_c(&o, *fmt); continue; }
        fmt++;
        int left = 0, zero = 0, plus = 0, space = 0, width = 0, prec = -1, lng = 0;
        for (;; fmt++) {
            if (*fmt == '-') left = 1;
            else if (*fmt == '0') zero = 1;
            else if (*fmt == '+') plus = 1;
            else if (*fmt == ' ') space = 1;
            else if (*fmt == '#') {}
            else break;
        }
        if (*fmt == '*') { width = va_arg(ap, int); fmt++; if (width < 0) { left = 1; width = -width; } }
        while (isdigit((unsigned char)*fmt)) width = width * 10 + (*fmt++ - '0');
        if (*fmt == '.') {
            fmt++; prec = 0;
            if (*fmt == '*') { prec = va_arg(ap, int); fmt++; }
            while (isdigit((unsigned char)*fmt)) prec = prec * 10 + (*fmt++ - '0');
        }
        while (*fmt == 'l' || *fmt == 'h' || *fmt == 'z' || *fmt == 'j' || *fmt == 't') { if (*fmt == 'l') lng++; fmt++; }
        char tmp[40]; const char *s = tmp; int len = 0, neg = 0;
        unsigned long long u = 0; int base = 10, upper = 0;
        switch (*fmt) {
        case 'd': case 'i': {
            long long v = lng >= 2 ? va_arg(ap, long long) : va_arg(ap, int);
            if (v < 0) { neg = 1; u = (unsigned long long)(-v); } else u = (unsigned long long)v;
            goto number;
        }
        case 'u': u = lng >= 2 ? va_arg(ap, unsigned long long) : va_arg(ap, unsigned); goto number;
        case 'x': base = 16; u = lng >= 2 ? va_arg(ap, unsigned long long) : va_arg(ap, unsigned); goto number;
        case 'X': base = 16; upper = 1; u = lng >= 2 ? va_arg(ap, unsigned long long) : va_arg(ap, unsigned); goto number;
        case 'o': base = 8; u = va_arg(ap, unsigned); goto number;
        case 'p': base = 16; u = (uintptr_t)va_arg(ap, void *); goto number;
        number: {
            char *e = tmp + sizeof tmp; char *p = e;
            if (!u && prec != 0) *--p = '0';
            while (u) { int d = (int)(u % base); *--p = (char)(d < 10 ? '0' + d : (upper ? 'A' : 'a') + d - 10); u /= base; }
            while (prec > 0 && e - p < prec) *--p = '0';
            if (neg) *--p = '-'; else if (plus) *--p = '+'; else if (space) *--p = ' ';
            s = p; len = (int)(e - p);
            if (zero && !left && prec < 0) {
                int pad = width - len;
                if (pad > 0) {
                    if (neg || plus || space) { out_c(&o, *s++); len--; width--; }
                    while (pad-- > 0) out_c(&o, '0');
                    width = 0;
                }
            }
            break;
        }
        case 'f': case 'g': case 'e': {
            double v = va_arg(ap, double);
            long iv = (long)v; long frac = (long)((v - iv) * 1000000);
            if (frac < 0) frac = -frac;
            snprintf(tmp, sizeof tmp, "%ld.%06ld", iv, frac);
            s = tmp; len = (int)strlen(tmp);
            break;
        }
        case 's': s = va_arg(ap, const char *); if (!s) s = "(null)"; len = (int)strnlen(s, prec >= 0 ? (size_t)prec : (size_t)-1); break;
        case 'c': tmp[0] = (char)va_arg(ap, int); len = 1; break;
        case '%': tmp[0] = '%'; len = 1; break;
        default: tmp[0] = '%'; tmp[1] = *fmt; len = 2; if (!*fmt) fmt--; break;
        }
        if (!left) for (int i = len; i < width; i++) out_c(&o, ' ');
        for (int i = 0; i < len; i++) out_c(&o, s[i]);
        if (left) for (int i = len; i < width; i++) out_c(&o, ' ');
    }
    if (o.cap) o.buf[o.len < o.cap ? o.len : o.cap - 1] = 0;
    return (int)o.len;
}
int snprintf(char *s, size_t n, const char *fmt, ...) { va_list ap; va_start(ap, fmt); int r = vsnprintf(s, n, fmt, ap); va_end(ap); return r; }
int vsprintf(char *s, const char *fmt, va_list ap) { return vsnprintf(s, 1 << 20, fmt, ap); }
int sprintf(char *s, const char *fmt, ...) { va_list ap; va_start(ap, fmt); int r = vsprintf(s, fmt, ap); va_end(ap); return r; }
int vfprintf(FILE *f, const char *fmt, va_list ap) {
    char buf[1024];
    int n = vsnprintf(buf, sizeof buf, fmt, ap);
    fwrite(buf, 1, n < (int)sizeof buf ? (size_t)n : sizeof buf - 1, f);
    return n;
}
int fprintf(FILE *f, const char *fmt, ...) { va_list ap; va_start(ap, fmt); int r = vfprintf(f, fmt, ap); va_end(ap); return r; }
int vprintf(const char *fmt, va_list ap) { return vfprintf(stdout, fmt, ap); }
int printf(const char *fmt, ...) { va_list ap; va_start(ap, fmt); int r = vfprintf(stdout, fmt, ap); va_end(ap); return r; }

/* sscanf/fscanf: enough for Doom's config file ("%s", "%d", "%x", "%i", "%[^\n]") */
static int vscan(const char *in, const char *fmt, va_list ap, const char **endp) {
    int n = 0;
    while (*fmt) {
        if (isspace((unsigned char)*fmt)) { while (isspace((unsigned char)*in)) in++; fmt++; continue; }
        if (*fmt != '%') { if (*in != *fmt) break; in++; fmt++; continue; }
        fmt++;
        int width = 0;
        while (isdigit((unsigned char)*fmt)) width = width * 10 + (*fmt++ - '0');
        if (!width) width = 1 << 20;
        if (*fmt == 'l') fmt++;
        if (*fmt == 'd' || *fmt == 'i' || *fmt == 'x' || *fmt == 'u') {
            while (isspace((unsigned char)*in)) in++;
            char *e;
            long v = *fmt == 'x' ? (long)strtoul(in, &e, 16) : strtol(in, &e, *fmt == 'i' ? 0 : 10);
            if (e == in) break;
            *va_arg(ap, int *) = (int)v; in = e; n++; fmt++;
        } else if (*fmt == 's') {
            while (isspace((unsigned char)*in)) in++;
            if (!*in) break;
            char *d = va_arg(ap, char *);
            while (*in && !isspace((unsigned char)*in) && width--) *d++ = *in++;
            *d = 0; n++; fmt++;
        } else if (*fmt == '[') {
            fmt++;
            int neg = *fmt == '^'; if (neg) fmt++;
            const char *set = fmt; while (*fmt && *fmt != ']') fmt++;
            size_t setlen = (size_t)(fmt - set); if (*fmt) fmt++;
            char *d = va_arg(ap, char *); int got = 0;
            while (*in && width--) {
                int inset = memchr(set, *in, setlen) != NULL || (setlen >= 2 && set[0] == '\\' && set[1] == 'n' && *in == '\n');
                if (inset == neg) break;
                *d++ = *in++; got = 1;
            }
            *d = 0; if (!got) break; n++;
        } else break;
    }
    if (endp) *endp = in;
    return n;
}
int sscanf(const char *s, const char *fmt, ...) { va_list ap; va_start(ap, fmt); int r = vscan(s, fmt, ap, NULL); va_end(ap); return r; }
int fscanf(FILE *f, const char *fmt, ...) {
    char line[512];
    if (!fgets(line, sizeof line, f)) return EOF;
    va_list ap; va_start(ap, fmt); int r = vscan(line, fmt, ap, NULL); va_end(ap);
    return r;
}

/* ------------------------------------------------------------------ maths
 * Soft-float and 64-bit division helpers come from LLVM compiler-rt (rv/crt). */
double fabs(double x) { return x < 0 ? -x : x; }
float fabsf(float x) { return x < 0 ? -x : x; }
/* compiler-rt rounding-mode hooks: no FPU, always round to nearest */
int __fe_getround(void) { return 0; }
int __fe_raise_inexact(void) { return 0; }

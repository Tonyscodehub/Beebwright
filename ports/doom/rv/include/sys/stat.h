#pragma once
#include <sys/types.h>
struct stat { off_t st_size; mode_t st_mode; };
int stat(const char *p, struct stat *s);
int mkdir(const char *p, mode_t m);
#define S_ISDIR(m) (((m) & 0170000) == 0040000)

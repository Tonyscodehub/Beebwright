#pragma once
#include <stddef.h>
#include <sys/types.h>
int unlink(const char *path);
int access(const char *path, int mode);
int usleep(unsigned us);
#define F_OK 0
#define R_OK 4
#define W_OK 2

/* Lets a build made on glibc 2.38 or newer run on glibc 2.35 (Ubuntu 22.04, Debian 12).
 * The newer headers send a few calls to functions that older systems don't have; these stand in
 * for them. Compiled without _GNU_SOURCE, so that the calls below stay the old ones. */
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <wchar.h>

long __isoc23_strtol(const char *s, char **e, int b) { return strtol(s, e, b); }
long long __isoc23_strtoll(const char *s, char **e, int b) { return strtoll(s, e, b); }
unsigned long __isoc23_strtoul(const char *s, char **e, int b) { return strtoul(s, e, b); }
unsigned long long __isoc23_strtoull(const char *s, char **e, int b) { return strtoull(s, e, b); }

int __isoc23_vsscanf(const char *s, const char *f, va_list a) { return vsscanf(s, f, a); }

int __isoc23_sscanf(const char *s, const char *f, ...) {
    va_list a;
    va_start(a, f);
    int n = vsscanf(s, f, a);
    va_end(a);
    return n;
}

int __isoc23_fscanf(FILE *in, const char *f, ...) {
    va_list a;
    va_start(a, f);
    int n = vfscanf(in, f, a);
    va_end(a);
    return n;
}

size_t strlcpy(char *to, const char *from, size_t size) {
    size_t length = strlen(from);
    if (size) {
        size_t n = length < size ? length : size - 1;
        memcpy(to, from, n);
        to[n] = '\0';
    }
    return length;
}

size_t strlcat(char *to, const char *from, size_t size) {
    size_t used = strnlen(to, size);
    return used == size ? size + strlen(from) : used + strlcpy(to + used, from, size - used);
}

size_t wcslcpy(wchar_t *to, const wchar_t *from, size_t size) {
    size_t length = wcslen(from);
    if (size) {
        size_t n = length < size ? length : size - 1;
        wmemcpy(to, from, n);
        to[n] = L'\0';
    }
    return length;
}

size_t wcslcat(wchar_t *to, const wchar_t *from, size_t size) {
    size_t used = 0;
    while (used < size && to[used])
        used++;
    return used == size ? size + wcslen(from) : used + wcslcpy(to + used, from, size - used);
}

/* fmod has a new version in 2.38: ask for the one every x86-64 system has. */
double old_fmod(double, double);
float old_fmodf(float, float);
__asm__(".symver old_fmod, fmod@GLIBC_2.2.5");
__asm__(".symver old_fmodf, fmodf@GLIBC_2.2.5");
double __wrap_fmod(double x, double y) { return old_fmod(x, y); }
float __wrap_fmodf(float x, float y) { return old_fmodf(x, y); }

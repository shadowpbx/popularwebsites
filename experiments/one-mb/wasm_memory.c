/* Freestanding WebAssembly memory routines for runtimes without bulk-memory instructions. */
#include <stddef.h>
void *memcpy(void *dst, const void *src, size_t n) {
    unsigned char *d = dst;
    const unsigned char *s = src;
    for (size_t j = 0; j < n; j++)
        d[j] = s[j];
    return dst;
}
void *memset(void *dst, int c, size_t n) {
    unsigned char *d = dst;
    for (size_t j = 0; j < n; j++)
        d[j] = (unsigned char)c;
    return dst;
}

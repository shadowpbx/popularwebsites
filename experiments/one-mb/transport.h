/* A base-248 transport for a local HTML file. Never emit NUL, CR, '<'
 * or one of the five undefined bytes in the Windows-1252 encoding.
 * Each block is decoded directly into the C index allocation. */
#ifndef CDX_TRANSPORT_H
#define CDX_TRANSPORT_H
#include <stdint.h>

enum { RADIX = 248, BASE = 32768, CHUNK = 24576, UNITS = 28000 };
static inline int allowed(unsigned c) {
    return c && c != 13 && c != 60 && c != 129 && c != 141 && c != 143 && c != 144 && c != 157;
}

#ifdef __wasm__
/* HTML has already been converted to UTF-16 by the browser. */
static unsigned loaded;
static unsigned digit(unsigned i) {
    static const uint16_t special[32] = {
        0x20ac, 0,      0x201a, 0x192,  0x201e, 0x2026, 0x2020, 0x2021, 0x2c6,  0x2030, 0x160,
        0x2039, 0x152,  0,      0x17d,  0,      0,      0x2018, 0x2019, 0x201c, 0x201d, 0x2022,
        0x2013, 0x2014, 0x2dc,  0x2122, 0x161,  0x203a, 0x153,  0,      0x17e,  0x178};
    unsigned c = response[i * 2] + 256u * response[i * 2 + 1];
    if (c > 255) {
        unsigned j = 0;
        while (j < 32 && special[j] != c)
            j++;
        if (j == 32)
            return RADIX;
        c = 128 + j;
    }
    if (!allowed(c))
        return RADIX;
    return c - 1 - (c > 13) - (c > 60) - (c > 129) - (c > 141) - (c > 143) - (c > 144) - (c > 157);
}
unsigned accept_block(unsigned units) {
    if (!file || ready || loaded >= size || units < 3 || units > UNITS)
        return 0;
    unsigned state = 0, i = 0;
    for (; i < 3; i++) {
        unsigned d = digit(i);
        if (d >= RADIX)
            return 0;
        state = state * RADIX + d;
    }
    if (state < BASE || state >= RADIX * BASE)
        return 0;
    unsigned end = size - loaded > CHUNK ? loaded + CHUNK : size;
    while (loaded < end) {
        file[loaded++] = state & 255;
        state >>= 8;
        while (state < BASE) {
            if (i == units)
                return 0;
            unsigned d = digit(i++);
            if (d >= RADIX)
                return 0;
            state = state * RADIX + d;
        }
    }
    return state == BASE && i == units ? loaded : 0;
}
#endif
#endif

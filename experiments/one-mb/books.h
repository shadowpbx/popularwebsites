/* A small adaptive arithmetic coder for the codebooks. It only runs at
 * build time and on startup. A context and a binary prefix select a pair
 * of counters. Rescale when either counter would overflow. */
#ifndef DOMAIN_BOOKS_H
#define DOMAIN_BOOKS_H
#include "format.h"
#include <stdint.h>

enum {
    H_HIGH,
    H_LOW,
    H_DELTA,
    H_KEEP,
    H_ADD,
    H_GAP,
    H_LEAD,
    H_END,
    H_FINAL,
    H_LETTER,
    H_CONTEXTS = H_LETTER + CHARS
};
typedef struct {
    uint8_t freq[H_CONTEXTS][256][2];
    uint32_t low, high, current;
    const uint8_t *in;
    unsigned pos, limit;
    void (*emit)(void *, unsigned);
    void *sink;
} Books;

static inline unsigned bit_reverse(unsigned n, unsigned len) {
    unsigned out = 0;
    for (unsigned i = 0; i < len; i++) {
        out = 2 * out + (n & 1);
        n >>= 1;
    }
    return out;
}
static inline unsigned next_byte(Books *h) {
    return h->pos < h->limit ? h->in[h->pos++] : 0;
}
static inline unsigned item(Books *h, unsigned context, unsigned width, unsigned value) {
    unsigned prefix = 1, base = 1u << width;
    while (width) {
        --width;
        uint8_t *counts = h->freq[context][prefix];
        unsigned p = ((2u * counts[0] + 1) << 15) / (counts[0] + counts[1] + 1u);
        uint32_t mid = h->low + (uint32_t)(((uint64_t)(h->high - h->low) * p) >> 16);
        unsigned bit = h->in ? h->current > mid : (value >> width) & 1;
        if (bit)
            h->low = mid + 1;
        else
            h->high = mid;
        if (counts[bit] == 255) {
            counts[0] = (counts[0] + 1) >> 1;
            counts[1] = (counts[1] + 1) >> 1;
        }
        ++counts[bit];
        prefix = prefix * 2 + bit;
        while ((h->low >> 24) == (h->high >> 24)) {
            if (h->in) {
                if (h->pos >= h->limit) {
                    h->pos = h->limit + 1;
                    return 0;
                }
                h->current = (h->current << 8) | next_byte(h);
            } else
                h->emit(h->sink, h->low >> 24);
            h->low <<= 8;
            h->high = (h->high << 8) | 255;
        }
    }
    return prefix - base;
}
#endif

/* A bytewise range coder. Intervals have 24 or more significant bits
 * before each prediction. The extra byte in low retains a pending carry. */
#ifndef DOMAIN_RANGE_H
#define DOMAIN_RANGE_H
#include "rows.h"

typedef struct {
    FILE *fp;
    uint64_t low;
    uint32_t range, code;
    unsigned pending, cache;
    int reading;
} Range;

static inline unsigned get_octet(FILE *fp) {
    int v = getc(fp);
    require(v != EOF, "truncated compressed data");
    return (unsigned)v;
}
static inline Range start(FILE *fp, int reading) {
    Range r = {.fp = fp, .range = UINT32_MAX, .pending = 1, .reading = reading};
    if (reading)
        for (int i = 0; i < 5; i++)
            r.code = (r.code << 8) | get_octet(fp);
    return r;
}
static inline void shift_low(Range *r) {
    uint32_t low = (uint32_t)r->low;
    if (low < 0xff000000u || (r->low >> 32)) {
        unsigned b = r->cache;
        do {
            putc((b + (unsigned)(r->low >> 32)) & 255, r->fp);
            b = 255;
        } while (--r->pending);
        r->cache = low >> 24;
    }
    r->pending++;
    r->low = low << 8;
}
static inline void normalize_range(Range *r) {
    while (r->range < (1u << 24)) {
        r->range <<= 8;
        if (r->reading)
            r->code = (r->code << 8) | get_octet(r->fp);
        else
            shift_low(r);
    }
}
static inline unsigned event(Range *r, unsigned value, unsigned probability_one) {
    uint32_t split = (r->range >> 16) * (65536 - probability_one);
    if (r->reading)
        value = r->code >= split;
    if (value) {
        if (r->reading)
            r->code -= split;
        else
            r->low += split;
        r->range -= split;
    } else
        r->range = split;
    normalize_range(r);
    return value;
}
static inline unsigned uniform(Range *r, unsigned value, unsigned count) {
    unsigned width = r->range / count;
    if (r->reading)
        value = r->code / width;
    require(value < count, "invalid uniform value");
    if (r->reading)
        r->code -= width * value;
    else
        r->low += width * value;
    r->range = width;
    normalize_range(r);
    return value;
}
static inline void finish(Range *r) {
    if (!r->reading)
        for (int i = 0; i < 5; i++)
            shift_low(r);
    else
        require(r->code == 0, "damaged range stream");
    require(!ferror(r->fp), "file error");
}
#endif

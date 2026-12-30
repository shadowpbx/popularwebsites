/* A small online logistic model for a sequence of symbols. All predictions
 * use only previously decoded bits, so the decoder can reproduce training.
 * Model parameters live in memory only. Every archive starts from zero. */
#ifndef DOMAIN_MODEL_H
#define DOMAIN_MODEL_H
#include "range.h"

enum { INPUTS = 12, MAX_LOGIT = 1500 };
typedef struct {
    uint16_t tag;
    uint8_t freq[2];
} Counts;
typedef struct {
    Counts *table;
    uint32_t mask;
    int16_t odds[256][256];
    uint16_t logistic[2 * MAX_LOGIT + 1];
    int32_t weights[768][INPUTS];
} Model;

static Model *model_new(unsigned bits) {
    require(bits >= 14 && bits <= 26, "unsupported model size");
    Model *m = allocate(1, sizeof(Model));
    m->mask = (1u << bits) - 1;
    m->table = allocate(m->mask + 1, sizeof(Counts));
    for (int i = 0; i < 256; i++)
        for (int j = 0; j < 256; j++)
            m->odds[i][j] = (int16_t)lround(128 * log((j + 0.3) / (i + 0.3)));
    for (int i = -MAX_LOGIT; i <= MAX_LOGIT; i++) {
        long z = lround(65536 / (1 + exp(-i / 128.0)));
        m->logistic[MAX_LOGIT + i] = (uint16_t)(z < 1 ? 1 : z > 65535 ? 65535 : z);
    }
    return m;
}
static inline uint32_t mix32(uint32_t x) {
    x ^= x >> 16;
    x *= 0x7feb352dU;
    x ^= x >> 15;
    x *= 0x846ca68bU;
    return x ^ (x >> 16);
}
static inline unsigned sym(Model *m, Range *r, unsigned value, int width, unsigned type,
                           const uint32_t *ctx, unsigned group) {
    unsigned tree = 1;
    for (int shift = width - 1; shift >= 0; --shift) {
        int x[INPUTS];
        Counts *counts[INPUTS];
        unsigned longest = 0, strength = 0;
        uint32_t node = mix32((type << 10) + tree);
        for (unsigned j = 0; j < INPUTS; ++j) {
            unsigned h = mix32(ctx[j] ^ node ^ (0x9e3779b9u * (j + 1)));
            Counts *set = &m->table[h & m->mask & ~3u];
            uint16_t tag = (uint16_t)((h >> 16) ^ (h << 14));
            Counts *p = set;
            if (p->tag != tag) {
                if (set[1].tag == tag)
                    p = set + 1;
                else if (set[2].tag == tag)
                    p = set + 2;
                else if (set[3].tag == tag)
                    p = set + 3;
                else {
                    /* Keep frequent contexts. On a miss replace the least
                     * frequent of four candidates. */
                    unsigned best = UINT32_MAX;
                    for (unsigned k = 0; k < 4; k++) {
                        unsigned score = set[k].freq[0] + set[k].freq[1];
                        if (score < best) {
                            best = score;
                            p = set + k;
                        }
                    }
                    *p = (Counts){.tag = tag};
                }
            }
            counts[j] = p;
            unsigned a = p->freq[0], b = p->freq[1];
            x[j] = m->odds[a][b];
            if (j < 8 && (a | b)) {
                longest = j;
                strength = 2 * (a + b >= 6) + (a * b == 0);
            }
        }
        /* Three additive sets of weights: symbol type, context reliability,
         * and position in the binary decision tree. */
        int32_t *w0 = m->weights[type * 8 + shift];
        int32_t *w1 = m->weights[64 + (type % 8) * 32 + longest * 4 + strength];
        int32_t *w2 = m->weights[320 + ((group * 17 + type * 67 + tree) % 448)];
        int z = 0;
        for (unsigned j = 0; j < INPUTS; j++)
            z += x[j] * (w0[j] + w1[j] + w2[j]);
        z /= 4096;
        if (z > MAX_LOGIT)
            z = MAX_LOGIT;
        if (z < -MAX_LOGIT)
            z = -MAX_LOGIT;
        int p = m->logistic[z + MAX_LOGIT];
        unsigned bit = event(r, (value >> shift) & 1, (unsigned)p);
        int error = (int)bit * 65536 - p;
        for (unsigned j = 0; j < INPUTS; ++j) {
            int diff = error * x[j];
            int32_t *weights[3] = {w0, w1, w2};
            for (unsigned k = 0; k < 3; k++) {
                int v = weights[k][j] + diff / (k == 2 ? 524288 : 1048576);
                weights[k][j] = v > 16384 ? 16384 : v < -16384 ? -16384 : v;
            }
            Counts *c = counts[j];
            if (c->freq[bit] >= 250) {
                c->freq[0] = (c->freq[0] + 1) / 2;
                c->freq[1] = (c->freq[1] + 1) / 2;
            }
            ++c->freq[bit];
        }
        tree = tree * 2 + bit;
    }
    return tree - (1u << width);
}
#endif

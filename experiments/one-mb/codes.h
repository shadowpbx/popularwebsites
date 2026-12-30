/* Canonical Huffman encoder, with separate length limits per dictionary.
 * Symbol frequencies, dictionary and all new code lengths are rebuilt here. */
#ifndef DOMAIN_CODES_H
#define DOMAIN_CODES_H
#include "rows.h"
#include "books.h"
enum { TOKEN_MAX = WORDS, SUFFIX_MAX = WORDS };

typedef struct {
    uint32_t pattern, width;
} Code;

typedef struct {
    uint64_t cost;
    unsigned id;
} Leaf;
static int node_order(const void *a, const void *b) {
    const Leaf *x = a, *y = b;
    if (x->cost != y->cost)
        return x->cost > y->cost ? 1 : -1;
    return (x->id > y->id) - (x->id < y->id);
}
static void mark(Code *book, Leaf **list, unsigned alphabet, unsigned level, unsigned index) {
    unsigned id = list[level][index].id;
    if (id < alphabet)
        book[id].width++;
    else {
        unsigned left = id - alphabet;
        mark(book, list, alphabet, level - 1, left);
        mark(book, list, alphabet, level - 1, left + 1);
    }
}
/* Length-limited Huffman by package-merge. On each level pair adjacent
 * items of the previous list, then merge the sums with the original
 * weights. Counting selected copies yields the code widths. */
static Code *limited(const uint32_t *freq, unsigned alphabet, unsigned limit) {
    require(limit && limit <= END_BITS, "invalid Huffman width");
    Code *out = allocate(alphabet, sizeof(Code));
    unsigned n = 0;
    for (unsigned i = 0; i < alphabet; i++)
        n += freq[i] != 0;
    require(n && n <= (1u << limit), "codebook size");
    Leaf *list[END_BITS];
    list[0] = allocate(n, sizeof(Leaf));
    unsigned count = 0;
    for (unsigned i = 0; i < alphabet; i++)
        if (freq[i])
            list[0][count++] = (Leaf){freq[i], i};
    qsort(list[0], n, sizeof(Leaf), node_order);
    for (unsigned level = 1; level < limit; level++) {
        Leaf *prev = list[level - 1], *next = list[level] = allocate(2 * n, sizeof(Leaf));
        unsigned i = 0, j = 0, k = 0;
        while (i < n || j + 1 < count) {
            uint64_t sum = j + 1 < count ? prev[j].cost + prev[j + 1].cost : UINT64_MAX;
            if (i < n && list[0][i].cost <= sum)
                next[k++] = list[0][i++];
            else {
                next[k++] = (Leaf){sum, alphabet + j};
                j += 2;
            }
        }
        count = k;
    }
    if (n == 1)
        out[list[0][0].id].width = 1;
    else
        for (unsigned j = 0; j < 2 * n - 2; j++)
            mark(out, list, alphabet, limit - 1, j);
    for (unsigned level = 0; level < limit; level++)
        free(list[level]);
    unsigned code = 0;
    for (unsigned bits = 1; bits <= limit; bits++) {
        code *= 2;
        for (unsigned i = 0; i < alphabet; i++)
            if (out[i].width == bits)
                out[i].pattern = bit_reverse(code++, bits);
    }
    require(code == (1u << limit) || n == 1, "incomplete prefix tree");
    return out;
}
static Code *huffman(const uint32_t *freq, unsigned n) {
    return limited(freq, n, MAX_BITS);
}
typedef struct {
    FILE *fp;
    uint32_t acc;
    unsigned used;
    uint32_t checksum;
    Books header;
} Writer;
static void byte(Writer *w, unsigned c) {
    putc(c & 255, w->fp);
    w->checksum = (w->checksum ^ (c & 255)) * 16777619u;
}
static void send_header(void *opaque, unsigned c) {
    byte(opaque, c);
}
static void number(Writer *w, unsigned v, unsigned bytes) {
    for (unsigned j = 0; j < bytes; j++) {
        byte(w, v);
        v >>= 8;
    }
}
static void bits(Writer *w, Code c) {
    require(c.width != 0, "missing Huffman code");
    w->acc |= (uint32_t)c.pattern << w->used;
    w->used += c.width;
    while (w->used >= 8) {
        byte(w, w->acc);
        w->acc >>= 8;
        w->used -= 8;
    }
}
/* Codes of a given width may be permuted without changing their cost.
 * Put similar strings next to each other so the header itself compresses.
 * Endings share more letters when counted from the right. */
typedef struct {
    unsigned id;
    char text[MAX_NAME + 1];
} Entry;
static int spelling(const void *x, const void *y) {
    return strcmp(((const Entry *)x)->text, ((const Entry *)y)->text);
}
static void short_number(Writer *w, unsigned v) {
    do {
        item(&w->header, H_DELTA, 8, (v & 127) | (v >= 128 ? 128 : 0));
        v >>= 7;
    } while (v);
}
static void align_bytes(Writer *w) {
    if (w->used)
        byte(w, w->acc);
    w->used = w->acc = 0;
}
static void book(Writer *w, Code *codes, unsigned n, const char *const *words, int flip,
                 unsigned *order) {
    unsigned position = 0;
    Entry *list = words ? allocate(n, sizeof(Entry)) : NULL;
    unsigned code = 0;
    const char *letters = ALPH;
    unsigned max_bits = words ? (flip ? END_BITS : MAX_BITS) : SHAPE_BITS;
    for (unsigned b = 1; b <= max_bits; b++) {
        unsigned count = 0;
        for (unsigned i = 0; i < n; i++)
            if (codes[i].width == b) {
                if (words) {
                    list[count].id = i;
                    size_t len = strlen(words[i]);
                    require(len <= MAX_NAME, "oversized dictionary entry");
                    memcpy(list[count].text, words[i], len + 1);
                    if (flip)
                        reverse(list[count].text);
                }
                count++;
            }
        require(count <= UINT16_MAX, "too many equal-width symbols");
        item(&w->header, H_HIGH, 8, count >> 8);
        item(&w->header, H_LOW, 8, count & 255);
        code *= 2;
        if (!words) {
            unsigned last = 0;
            for (unsigned i = 0; i < n; i++)
                if (codes[i].width == b) {
                    short_number(w, i - last);
                    last = i;
                }
        } else {
            qsort(list, count, sizeof(*list), spelling);
            const char *prev = "";
            for (unsigned j = 0; j < count; j++) {
                char *s = list[j].text;
                if (order)
                    order[position++] = list[j].id;
                codes[list[j].id].pattern = bit_reverse(code++, b);
                unsigned keep = prefix(prev, s), add = strlen(s) - keep;
                item(&w->header, H_KEEP, 8, keep);
                item(&w->header, H_ADD, 8, add);
                for (unsigned k = keep; s[k]; k++) {
                    unsigned prev_id = k ? 1 + (strchr(letters, s[k - 1]) - letters) : 0;
                    item(&w->header, H_LETTER + prev_id, 6, strchr(letters, s[k]) - letters);
                }
                prev = s;
            }
        }
    }
    free(list);
}
#endif

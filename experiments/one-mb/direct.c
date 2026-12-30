/* CDX7 reader. The checked pass builds a sparse seek directory while
 * validating every record. Queries only decode rows which they visit. */
#include "search.h"
#include "format.h"
#include "books.h"
#ifndef __wasm__
#include <stdlib.h>
#endif

enum {
    TABLE = 1 << TOKEN_ROOT,
    SLOTS = CHARS * CHARS,
    OFFSET_BITS = 26,
    TRANS = 1 << GAP_BITS,
    OFFSET_MASK = (1 << OFFSET_BITS) - 1,
    SHAPE_SLOTS = 1 << SHAPE_ROOT,
    END_SLOTS = 1 << END_ROOT
};
enum { PREFIX, EXACT, CONTAINS, SUFFIX };
static const uint8_t alphabet[] = "\0" ALPH;
typedef struct {
    uint8_t text[MAX_NAME + 8];
    unsigned len, value, offset, left;
} Name;

typedef struct {
    uint32_t shape[GROUPS * SHAPE_SLOTS], tail[END_SLOTS * 2], token[TABLE * 2];
    uint32_t extra[EXTRA_SLOTS];
    uint64_t words[WORDS];
    uint32_t transition[CHARS * 2][TRANS], lead[LEADS * 2];
    uint8_t tails[TAIL_BYTES];
    uint32_t bucket[SLOTS + 1];
    uint8_t ordinal[256];
    uint64_t seen[20];
    struct {
        unsigned offset, total;
    } ends[4096];
} Tables;

static Tables dict;
static unsigned word_count, tail_count;
/* The secondary lead table is scratch space until the spelling books are read. */
#define tail_symbols (dict.lead + LEADS)
#define token_symbols (dict.lead + LEADS + WORDS)
static uint64_t *anchor;
static uint8_t *file;
static const uint8_t *stream;
static unsigned size, count, stride, blocks, data_bits, ready, attempted;
static uint8_t input[MAX_INPUT];
_Alignas(2) static uint8_t response[56000];
/* The transport step is over when open_index runs. Reuse the output
 * buffer for the first-fragment tables until the first query. */
#define lead_letter (response)
#define token_length (response + WORDS)
_Static_assert(2 * WORDS <= sizeof(response), "spelling scratch area");
_Static_assert(2 * WORDS <= LEADS, "temporary spelling tables");
_Static_assert(SHAPE_BITS + END_BITS + 16 <= 57, "row metadata window");
_Static_assert(3 * MAX_BITS <= 57, "three-fragment window");
_Static_assert(LEAD_EXTRA >= 1, "first-fragment table alignment");
#include "transport.h"

#ifdef __wasm__
/* The freestanding module grows once for input and once for anchors. */
extern uint8_t __heap_base;
static void *reserve(uintptr_t base, size_t bytes) {
    uintptr_t pages = (base + bytes + 65535) >> 16;
    size_t have = __builtin_wasm_memory_size(0);
    if (pages > have && __builtin_wasm_memory_grow(0, pages - have) == (size_t)-1)
        return NULL;
    return (void *)base;
}
#endif
uint8_t *allocate(size_t bytes) {
    if (file || bytes < 111 || bytes > 7800000)
        return NULL;
    size = bytes;
#ifdef __wasm__
    file = reserve((uintptr_t)&__heap_base, bytes);
#else
    file = malloc(bytes);
#endif
    return file;
}
size_t directory_size(void) {
    return ready ? sizeof(dict) + blocks * sizeof(uint64_t) : 0;
}
size_t origins(void) {
    return ready ? 1000000 : 0;
}
uint8_t *query_buffer(void) {
    return input;
}
const uint8_t *response_buffer(void) {
    return response;
}

static inline unsigned le32(const uint8_t *p) {
    return (unsigned)p[0] | ((unsigned)p[1] << 8) | ((unsigned)p[2] << 16) | ((unsigned)p[3] << 24);
}
static inline uint64_t window(unsigned bit) {
    uint64_t word;
    __builtin_memcpy(&word, stream + (bit >> 3), 8);
#if __BYTE_ORDER__ == __ORDER_BIG_ENDIAN__
    word = __builtin_bswap64(word);
#endif
    return word >> (bit & 7);
}

/* Long canonical codes need a second lookup. They arrive in order of
 * increasing width, with each prefix contiguous. Grow only the current
 * subtable. Direct entries store the consumed width in the low nibble.
 * Pointers to secondary tables instead have a zero low nibble, a 12-bit
 * mask and the one-based start of the subtable. */
static unsigned extra_used;
static bool place(uint32_t *table, unsigned root, unsigned rev, unsigned width, uint32_t val) {
    if (width <= root) {
        for (unsigned j = rev; j < (1u << root); j += 1u << width)
            table[j] = (val << 4) | width;
        return true;
    }

    uint32_t *p = table + (rev & ((1u << root) - 1));
    unsigned base = extra_used, filled = 0;
    if (*p) {
        if ((*p & 15) || !(*p >> 16))
            return false;
        base = (*p >> 16) - 1;
        filled = ((*p >> 4) & 4095u) + 1;
        if (base + filled != extra_used)
            return false;
    }
    unsigned rest = width - root;
    if (rest > 12)
        return false;
    unsigned slots = 1u << rest;
    if (slots < filled || base + slots > EXTRA_SLOTS)
        return false;
    for (unsigned k = filled; k && k < slots; k *= 2)
        __builtin_memcpy(dict.extra + base + k, dict.extra + base, k * sizeof(uint32_t));
    extra_used = base + slots;
    *p = ((base + 1) << 16) | ((slots - 1) << 4);
    dict.extra[base + (rev >> root)] = (val << 4) | rest;
    return true;
}

static inline uint32_t lookup(const uint32_t *table, unsigned root, uint64_t bits, unsigned *used) {
    uint32_t v = table[bits & ((1u << root) - 1)];
    if (!(v & 15)) {
        if (!v)
            return 0;
        unsigned index = (v >> 16) - 1 + ((bits >> root) & ((v >> 4) & 4095u));
        v = dict.extra[index];
        *used += root;
    }
    *used += v & 15;
    return v;
}

static bool read_book(Books *h, uint32_t *table, unsigned kind) {
    const char *letters = ALPH;
    unsigned code = 0, words = 0, space = 1, symbols = 0;
    unsigned root = kind == 0 ? SHAPE_ROOT : kind == 1 ? END_ROOT : TOKEN_ROOT;
    unsigned max = kind == 0 ? SHAPE_BITS : kind == 1 ? END_BITS : MAX_BITS;
    for (unsigned width = 1; width <= max; width++) {
        unsigned n = item(h, H_HIGH, 8, 0) << 8;
        n += item(h, H_LOW, 8, 0);
        if (h->pos > h->limit)
            return false;
        code *= 2;
        symbols += n;
        if (code + n > (1u << width))
            return false;
        unsigned last = 0;
        uint8_t prev[MAX_NAME];
        for (unsigned i = 0; i < n; i++, code++) {
            unsigned val;
            if (kind == 0) {
                unsigned delta = 0;
                for (unsigned shift = 0;; shift += 7) {
                    if (h->pos > h->limit || shift > 14)
                        return false;
                    unsigned v = item(h, H_DELTA, 8, 0);
                    delta |= (v & 127) << shift;
                    if (!(v & 128))
                        break;
                }
                val = last + delta;
                if (val >= (1u << 19))
                    return false;
                last = val;
            } else {
                unsigned keep = item(h, H_KEEP, 8, 0);
                unsigned add = item(h, H_ADD, 8, 0);
                unsigned len = keep + add;
                if (keep > last || len > MAX_NAME || words >= WORDS)
                    return false;
                last = len;
                for (unsigned j = keep; j < len; j++) {
                    unsigned prev_id = j ? dict.ordinal[prev[j - 1]] : 0;
                    unsigned id = item(h, H_LETTER + prev_id, 6, 0);
                    if (id >= CHARS - 1u)
                        return false;
                    prev[j] = letters[id];
                }
                if (h->pos > h->limit)
                    return false;
                if (kind == 1) {
                    if (space + 1 + len + 8 > sizeof(dict.tails))
                        return false;
                    val = (space << 8) | len;
                    tail_symbols[words] = val;
                    tail_count = words + 1;
                    dict.tails[space++] = len;
                    for (unsigned j = 0; j < len; j++)
                        dict.tails[space++] = prev[len - 1 - j];
                } else {
                    if (!len || len > 8)
                        return false;
                    __builtin_memcpy(&dict.words[words], prev, len);
                    lead_letter[words] = dict.ordinal[prev[0]];
                    token_length[words] = len;
                    word_count = words + 1;
                    val = (words << 4) | len;
                    token_symbols[words] = val;
                }
                ++words;
            }
            unsigned rev = bit_reverse(code, width);
            if (!place(table, root, rev, width, val))
                return false;
        }
    }
    if (h->pos > h->limit)
        return false;
    return code == (1u << max) || (code == (1u << (max - 1)) && symbols == 1);
}

/* Reuse the primary spelling lists. Only code lengths change. */
static bool alternate(Books *h, unsigned context, unsigned count, uint32_t *target,
                      uint32_t *symbols, unsigned root, unsigned max) {
    unsigned code = 0;
    uint8_t lengths[WORDS];
    for (unsigned k = 0; k < count; k++) {
        lengths[k] = item(h, context, 5, 0);
        if (lengths[k] > max)
            return false;
    }
    if (h->pos > h->limit)
        return false;
    for (unsigned width = 1; width <= max; width++) {
        code *= 2;
        for (unsigned k = 0; k < count; k++)
            if (lengths[k] == width) {
                if (code >= (1u << width))
                    return false;
                unsigned rev = bit_reverse(code++, width);
                if (!place(target, root, rev, width, symbols[k]))
                    return false;
            }
    }
    return code == (1u << max);
}

/* Small conditional tables introduce the first fragment in a row. Every
 * transition identifies a subtable by mask and base. Bases are multiples
 * of four, leaving two spare bits for the mask. */
static bool first_book(Books *h, unsigned solo) {
    uint8_t widths[CHARS][CHARS], lead[WORDS];
    for (unsigned i = 0; i < CHARS; i++)
        for (unsigned j = 0; j < CHARS; j++) {
            widths[i][j] = item(h, H_GAP, 4, 0);
            if (widths[i][j] > GAP_BITS || (!j && widths[i][j]))
                return false;
        }
    for (unsigned k = 0; k < word_count; k++)
        lead[k] = item(h, H_LEAD, 4, 0);
    if (h->pos > h->limit)
        return false;
    unsigned start = 0, group[CHARS] = {0};
    /* Iterate the symbols for each letter in dictionary order. */
    uint16_t list[WORDS], begin[CHARS + 1] = {0}, where[CHARS] = {0};
    for (unsigned i = 0; i < word_count; i++)
        if (lead[i])
            begin[lead_letter[i] + 1]++;
    for (unsigned ch = 1; ch <= CHARS; ch++)
        begin[ch] += begin[ch - 1];
    for (unsigned i = 0; i < word_count; i++)
        if (lead[i]) {
            unsigned ch = lead_letter[i];
            list[begin[ch] + where[ch]++] = i;
        }
    for (unsigned ch = 1; ch < CHARS; ch++) {
        unsigned n = where[ch];
        if (!n)
            continue;
        unsigned limit = 1;
        while ((1u << limit) < n)
            limit++;
        limit += LEAD_EXTRA;
        unsigned slots = 1u << limit;
        if (start + slots > LEADS || limit > 14)
            return false;
        group[ch] = (start << 16) | ((slots - 1) << 4);
        unsigned code = 0, used = 0;
        for (unsigned width = 1; width <= limit; width++) {
            code *= 2;
            for (unsigned v = begin[ch]; v < begin[ch + 1]; v++) {
                unsigned k = list[v];
                if (lead[k] != width)
                    continue;
                if (code >= (1u << width))
                    return false;
                unsigned rev = bit_reverse(code++, width);
                for (unsigned j = rev; j < slots; j += 1u << width)
                    dict.lead[solo * LEADS + start + j] = (k << 8) | (token_length[k] << 4) | width;
                used++;
            }
        }
        if (used != n || (code != slots && !(n == 1 && code == slots / 2)))
            return false;
        start += slots;
    }
    for (unsigned i = 0; i < CHARS; i++) {
        unsigned code = 0;
        for (unsigned width = 1; width <= GAP_BITS; width++) {
            code *= 2;
            for (unsigned j = 1; j < CHARS; j++)
                if (widths[i][j] == width) {
                    if (code >= (1u << width) || !group[j])
                        return false;
                    unsigned rev = bit_reverse(code++, width);
                    for (unsigned k = rev; k < TRANS; k += 1u << width)
                        dict.transition[i + solo * CHARS][k] = group[j] | width;
                }
        }
    }
    return true;
}
static inline unsigned min_u(unsigned a, unsigned b) {
    return a < b ? a : b;
}
static inline int compare(const uint8_t *a, const uint8_t *b, unsigned n) {
    for (unsigned j = 0; j < n; j++)
        if (a[j] != b[j])
            return (int)a[j] - b[j];
    return 0;
}
static inline bool read_name(unsigned *bit, Name *key, bool check) {
    unsigned pos = *bit;
    if (check && pos >= data_bits)
        return false;
    uint64_t w = window(pos);
    unsigned used = 0;
    unsigned a = lookup(dict.shape + key->offset, SHAPE_ROOT, w, &used);
    unsigned b = lookup(dict.tail + ((a >> 4) & 1) * END_SLOTS, END_ROOT, w >> used, &used);
    if (check && (!a || !b))
        return false;
    unsigned shape = a >> 4, len = shape >> 11, n = (shape >> 3) & 255;
    if (check && len > key->len)
        return false;
    unsigned value = (shape & 3) << 16;
    if (shape & 4) {
        unsigned port = (unsigned)(w >> used) & 65535;
        if (check && !port)
            return false;
        value |= port;
        used += 16;
    }
    pos += used;
    if (n) {
        unsigned prior = key->len ? dict.ordinal[key->text[len]] : key->value;
        if (check && pos >= data_bits)
            return false;
        uint64_t buf = window(pos);
        unsigned g = dict.transition[prior + (n == 1) * CHARS][buf & (TRANS - 1)];
        unsigned index = ((g >> 16) & ~3u) + ((buf >> (g & 15)) & ((g >> 4) & 16383u));
        unsigned t = dict.lead[(n == 1) * LEADS + index];
        if (check && (!g || !t))
            return false;
        __builtin_memcpy(key->text + len, &dict.words[t >> 8], 8);
        pos += (g & 15) + (t & 15);
        len += (t >> 4) & 15;
        n--;
    }
    if (!check)
        while (n >= 3) {
            uint64_t buf = window(pos);
            unsigned consumed = 0;
            unsigned x = lookup(dict.token, TOKEN_ROOT, buf, &consumed);
            unsigned y = lookup(dict.token, TOKEN_ROOT, buf >> consumed, &consumed);
            unsigned z =
                lookup(dict.token + (n == 3) * TABLE, TOKEN_ROOT, buf >> consumed, &consumed);
            __builtin_memcpy(key->text + len, &dict.words[x >> 8], 8);
            len += (x >> 4) & 15;
            __builtin_memcpy(key->text + len, &dict.words[y >> 8], 8);
            len += (y >> 4) & 15;
            __builtin_memcpy(key->text + len, &dict.words[z >> 8], 8);
            len += (z >> 4) & 15;
            pos += consumed;
            n -= 3;
        }
    for (unsigned j = 0; j < n; j++) {
        if (check && (pos >= data_bits || len > MAX_NAME))
            return false;
        unsigned consumed = 0;
        unsigned t = lookup(dict.token + (j + 1 == n) * TABLE, TOKEN_ROOT, window(pos), &consumed);
        if (check && !t)
            return false;
        __builtin_memcpy(key->text + len, &dict.words[t >> 8], 8);
        pos += consumed;
        len += (t >> 4) & 15;
    }
    const uint8_t *end = dict.tails + (b >> 12) + 1;
    unsigned ext = (b >> 4) & 255;
    if (check && (pos > data_bits || len + ext > MAX_NAME))
        return false;
    if (ext <= 8)
        __builtin_memcpy(key->text + len, end, 8);
    else
        __builtin_memcpy(key->text + len, end, ext);
    key->len = len + ext;
    key->text[key->len] = 0;
    key->value = value;
    unsigned shared = shape >> 11;
    key->offset = (shared < GROUPS - 1 ? shared + 1 : GROUPS - 1) * SHAPE_SLOTS;
    if (!--key->left) {
        key->left = stride;
        key->offset = 0;
    }
    *bit = pos;
    return true;
}

/* A base-40 tag for six characters occupies 32 bits. Six more bits give
 * the previous letter required to restart a block. 26 bits remain for
 * the bit position. */
static inline uint64_t tag(const uint8_t *s, unsigned n, bool high) {
    uint32_t x = 0;
    for (unsigned i = 0; i < KEY_LEN; i++)
        x = x * 40 + (i < n ? dict.ordinal[s[i]] : high ? 39 : 0);
    return x;
}
static inline unsigned restore(unsigned block, Name *key) {
    uint64_t v = anchor[block];
    uint32_t x = (uint32_t)(v >> 32);
    for (unsigned i = KEY_LEN; i; i--) {
        key->text[i - 1] = alphabet[x % 40];
        x /= 40;
    }
    key->len = 0;
    key->offset = 0;
    key->left = stride;
    key->value = (v >> OFFSET_BITS) & 63;
    return v & OFFSET_MASK;
}
/* Store exact totals for common dot suffixes already in the file. Different
 * prefix splits can encode the same spelling, so count reconstructed names
 * during validation. Unknown endings always fall back to a full scan. */
static inline unsigned suffix_slot(const uint8_t *s, unsigned n, unsigned hash) {
    unsigned k = (hash * 2654435769u) >> (32 - 12);
    while (dict.ends[k].offset) {
        const uint8_t *p = dict.tails + dict.ends[k].offset;
        if (*p == n && !compare(s, p + 1, n))
            break;
        k = (k + 1) & 4095;
    }
    return k;
}
static inline unsigned suffix_hash(const uint8_t *s, unsigned n) {
    unsigned h = 0;
    while (n)
        h = h * 31 + s[--n];
    return h;
}
static void register_endings(void) {
    unsigned stored = 0;
    for (unsigned i = 0; i < tail_count; i++) {
        unsigned offset = tail_symbols[i] >> 8;
        const uint8_t *s = dict.tails + offset + 1;
        unsigned n = s[-1];
        if (!n || *s != '.' || n > 12)
            continue;
        unsigned k = suffix_slot(s, n, suffix_hash(s, n));
        if (!dict.ends[k].offset) {
            dict.ends[k].offset = offset;
            if (++stored == 2048)
                break;
        }
    }
}
/* Validate labels and update suffix counts in one backwards traversal. */
static inline bool inspect(const Name *key) {
    unsigned h = 0, last = 0;
    uint64_t seen = 0;
    const uint8_t *end = key->text + key->len;
    for (unsigned i = 1; i <= key->len; i++) {
        const uint8_t *p = end - i;
        h = h * 31 + *p;
        seen |= UINT64_C(1) << dict.ordinal[*p];
        if (*p == '.') {
            if (i - last < 2 || i - last > 64)
                return false;
            if (i <= 12) {
                unsigned k = suffix_slot(p, i, h);
                if (dict.ends[k].offset)
                    dict.ends[k].total++;
            }
            last = i;
        }
    }
    /* Add one to the counters of all distinct characters in this name
     * in parallel. 20 bits suffice for at most one million names. */
    for (unsigned bit = 0; seen; bit++) {
        uint64_t carry = dict.seen[bit] & seen;
        dict.seen[bit] ^= seen;
        seen = carry;
    }
    return last && key->len > last && key->len - last <= 63 &&
           (!(key->value & 65536) || key->len <= MAX_NAME - 4);
}

static bool check_stream(void) {
    unsigned pos = 0, block = 0, bucket = 0, next = 0;
    Name prev = {0}, key = {.left = stride};
    for (unsigned i = 0; i < count; i++) {
        unsigned start = pos;

        if (!read_name(&pos, &key, true) || !inspect(&key))
            return false;
        int order = compare(prev.text, key.text, min_u(prev.len, key.len));
        if (order > 0 || (order == 0 && prev.len >= key.len))
            return false;
        if (i == next) {
            unsigned id = dict.ordinal[key.text[0]] * 40 + dict.ordinal[key.text[1]];
            while (bucket <= id)
                dict.bucket[bucket++] = block;
            unsigned used = 0;
            unsigned k = lookup(dict.shape, SHAPE_ROOT, window(start), &used) >> 15;
            if (k > KEY_LEN)
                return false;
            unsigned prior = k < prev.len ? dict.ordinal[prev.text[k]] : 0;
            anchor[block++] =
                (tag(key.text, key.len, false) << 32) | (prior << OFFSET_BITS) | start;
            next += stride;
        }
        __builtin_memcpy(prev.text, key.text, key.len);
        prev.len = key.len;
    }
    while (bucket <= SLOTS)
        dict.bucket[bucket++] = block;
    return ((pos + 7) & ~7u) == data_bits && !window(pos);
}
size_t open_index(void) {
    if (ready)
        return count;
#ifdef __wasm__
    /* A raw .cdx copy does not use the HTML transport at all. */
    if (loaded && loaded != size)
        return 0;
#endif
    if (!file || attempted)
        return 0;
    attempted = 1;
    if (le32(file) != CDX_MAGIC)
        return 0;
    unsigned hash = 2166136261u;
    for (unsigned i = 0; i < size - 4; i++)
        hash = (hash ^ file[i]) * 16777619u;
    if (hash != le32(file + size - 4))
        return 0;
    for (unsigned i = size - 12; i < size - 4; i++)
        if (file[i])
            return 0;
    count = le32(file + 4);
    stride = file[8];
    if (!count || count > 1000000 || !stride || stride > BLOCK_LIMIT)
        return 0;
    blocks = (count + stride - 1) / stride;
    size_t bytes = blocks * sizeof(uint64_t);
    if (sizeof(dict) + size + bytes > 9400000)
        return 0;
    for (unsigned i = 1; i < sizeof(alphabet) - 1; i++)
        dict.ordinal[alphabet[i]] = i;
    Books header = {.in = file, .pos = 9, .limit = size - 12, .high = UINT32_MAX};
    for (unsigned j = 0; j < 4; j++)
        header.current = (header.current << 8) | next_byte(&header);
    for (unsigned j = 0; j < GROUPS; j++)
        if (!read_book(&header, dict.shape + j * SHAPE_SLOTS, 0))
            return 0;
    if (!read_book(&header, dict.tail, 1) || !read_book(&header, dict.token, 2) ||
        !alternate(&header, H_END, tail_count, dict.tail + END_SLOTS, tail_symbols, END_ROOT,
                   END_BITS) ||
        !alternate(&header, H_FINAL, word_count, dict.token + TABLE, token_symbols, TOKEN_ROOT,
                   MAX_BITS) ||
        !first_book(&header, 0))
        return 0;
    register_endings();
    __builtin_memset(dict.lead + LEADS, 0, 2 * WORDS * sizeof(uint32_t));
    if (!first_book(&header, 1) || header.current != header.low)
        return 0;
    stream = file + header.pos;
    data_bits = (size - 12 - header.pos) * 8;
#ifdef __wasm__
    anchor = reserve(((uintptr_t)file + size + 7) & ~(uintptr_t)7, bytes);
#else
    anchor = malloc(bytes);
#endif
    if (!anchor || !check_stream())
        return 0;
    ready = 1;
    return count;
}

static inline int compare_target(const Name *key, const uint8_t *s, unsigned n, bool high) {
    int d = compare(key->text, s, min_u(n, key->len));
    if (d)
        return d;
    if (high && key->len >= n)
        return -1;
    return (int)key->len - (int)n;
}

/* A lower-bound search also returns the row and the stream position
 * just after it. The first page and the suggested names can continue
 * from there without seeking back to the start of the same block. */
typedef struct {
    Name key;
    unsigned row, pos;
} Cursor;

static unsigned bound(const uint8_t *s, unsigned n, bool high, Cursor *at) {
    unsigned lo = 0, hi = blocks;
    uint64_t wanted = tag(s, n, high);
    if (n >= 2) {
        unsigned bucket = 40 * dict.ordinal[s[0]] + dict.ordinal[s[1]];
        lo = dict.bucket[bucket];
        hi = dict.bucket[bucket + 1];
    }
    Name scratch;
    Name *key = at ? &at->key : &scratch;
    while (lo < hi) {
        unsigned mid = (lo + hi) / 2;
        uint64_t t = anchor[mid] >> 32;
        bool less = t < wanted;
        if (t == wanted) {
            if (n <= KEY_LEN)
                less = high;
            else {
                unsigned pos = restore(mid, key);
                read_name(&pos, key, false);
                int order = compare_target(key, s, n, high);
                if (!order && at) {
                    at->pos = pos;
                    at->row = mid * stride;
                    return at->row;
                }
                less = order < 0;
            }
        }
        if (less)
            lo = mid + 1;
        else
            hi = mid;
    }
    unsigned block = lo ? lo - 1 : 0;
    unsigned pos = restore(block, key);
    unsigned i = block * stride;
    unsigned end = min_u(count, i + stride + (at != NULL));
    for (; i < end; i++) {
        read_name(&pos, key, false);
        if (compare_target(key, s, n, high) >= 0)
            break;
    }
    if (at) {
        at->row = i;
        at->pos = pos;
        if (i == count)
            key->len = 0;
    }
    return i;
}
static unsigned outpos;
static inline void put(const uint8_t *s, unsigned len) {
    __builtin_memcpy(response + outpos, s, len);
    outpos += len;
}
#define LITERAL(s) put((const uint8_t *)(s), sizeof(s) - 1)
static inline void integer(unsigned value) {
    uint8_t buf[10];
    unsigned i = 10;
    do {
        buf[--i] = '0' + value % 10;
        value /= 10;
    } while (value);
    put(buf + i, 10 - i);
}
static inline void append_row(const Name *key) {
    put(key->text, key->len);
    if (key->value & 131072)
        LITERAL("\thttp://");
    else
        LITERAL("\thttps://");
    if (key->value & 65536)
        LITERAL("www.");
    put(key->text, key->len);
    if (key->value & 65535) {
        LITERAL(":");
        integer(key->value & 65535);
    }
    LITERAL("\n");
}
static inline uint64_t word8(const uint8_t *p) {
    uint64_t w;
    __builtin_memcpy(&w, p, 8);
#if __BYTE_ORDER__ == __ORDER_BIG_ENDIAN__
    w = __builtin_bswap64(w);
#endif
    return w;
}
static inline bool has_zero(uint64_t w) {
    return (w - UINT64_C(0x0101010101010101)) & ~w & UINT64_C(0x8080808080808080);
}
static inline bool match_end(const uint8_t *s, unsigned len, const uint8_t *needle, unsigned n) {
    if (len < n)
        return false;
    if (n <= 8)
        return ((word8(s + len - n) ^ word8(needle)) << (64 - n * 8)) == 0;
    return !compare(s + len - n, needle, n);
}
static inline bool contains(const uint8_t *s, unsigned len, const uint8_t *needle, unsigned n) {
    if (len < n)
        return false;
    if (n == 1) {
        uint64_t b = needle[0] * UINT64_C(0x0101010101010101);
        for (unsigned k = 0; k < len; k += 8) {
            uint64_t z = word8(s + k) ^ b;
            if (!has_zero(z))
                continue;
            if (len - k >= 8)
                return true;
            for (unsigned j = k; j < len; j++)
                if (s[j] == *needle)
                    return true;
        }
        return false;
    }
    unsigned i = 0;
    uint64_t f = needle[0] * UINT64_C(0x0101010101010101);
    for (; i <= len - n; i += 8) {
        uint64_t a = word8(s + i) ^ f;
        if (!has_zero(a))
            continue;
        uint64_t b = word8(s + i + n - 1) ^ (needle[n - 1] * UINT64_C(0x0101010101010101));
        uint64_t z = a | b;
        if (!has_zero(z))
            continue;
        for (unsigned j = i; j < min_u(i + 8, len - n + 1); j++)
            if (s[j] == needle[0] && !compare(s + j + 1, needle + 1, n - 1))
                return true;
    }
    return false;
}
static inline void copy_name(Name *out, const Name *in) {
    out->len = in->len;
    out->value = in->value;
    __builtin_memcpy(out->text, in->text, in->len);
}
typedef struct {
    Name rows[MAX_PAGE];
    unsigned used;
} Page;

static void range_page(Page *page, unsigned start, unsigned total, unsigned offset, unsigned limit,
                       bool reverse, const Cursor *lower) {
    if (offset >= total)
        return;
    unsigned take = min_u(total - offset, limit);
    unsigned first = start + (reverse ? total - offset - take : offset);
    Name key;
    unsigned pos;
    if (lower && first == start) {
        key = lower->key;
        pos = lower->pos;
    } else {
        unsigned block = first / stride;
        pos = restore(block, &key);
        for (unsigned i = block * stride; i <= first; ++i)
            read_name(&pos, &key, false);
    }
    for (unsigned i = 0; i < take; ++i) {
        if (i)
            read_name(&pos, &key, false);
        copy_name(&page->rows[reverse ? take - 1 - i : i], &key);
    }
    page->used = take;
}

/* Count hits from two independent blocks at a time. The directory lets us
 * revisit only the blocks that actually supply visible results. */
static inline bool matches(const Name *key, const uint8_t *s, unsigned n, unsigned mode) {
    return mode == SUFFIX ? match_end(key->text, key->len, s, n)
                          : contains(key->text, key->len, s, n);
}
static unsigned scan_page(Page *page, const uint8_t *s, unsigned n, unsigned mode, unsigned offset,
                          unsigned limit, bool reverse) {
    unsigned total = 0, expected = UINT32_MAX;
    if (mode == CONTAINS && n == 1) {
        expected = 0;
        for (unsigned bit = 0; bit < 20; bit++)
            expected |= ((dict.seen[bit] >> dict.ordinal[*s]) & 1) << bit;
    }
    if (mode == SUFFIX && n <= 12 && s[0] == '.') {
        unsigned k = suffix_slot(s, n, suffix_hash(s, n));
        if (dict.ends[k].offset)
            expected = dict.ends[k].total;
    }
    /* A page near the end of a counted result set can be read from the
     * opposite end. Place rows in the requested order as we decode them. */
    bool flip = false;
    if (expected != UINT32_MAX) {
        if (offset >= expected)
            return expected;
        limit = min_u(limit, expected - offset);
        unsigned after = expected - offset - limit;
        if (after < offset) {
            offset = after;
            reverse = !reverse;
            flip = true;
        }
    }
    Name a = {0}, b = {0};
    for (unsigned i = 0; i < blocks; i += 2) {
        unsigned active = min_u(blocks - i, 2);
        unsigned first = reverse ? blocks - i - active : i;
        unsigned x = restore(first, &a);
        unsigned y = restore(first + active - 1, &b);
        unsigned na = min_u(stride, count - first * stride),
                 nb = active == 2 ? min_u(stride, count - (first + 1) * stride) : 0;
        unsigned ma = 0, mb = 0;
        for (unsigned j = 0; j < nb; j++) {
            read_name(&x, &a, false);
            read_name(&y, &b, false);
            ma |= (unsigned)matches(&a, s, n, mode) << j;
            mb |= (unsigned)matches(&b, s, n, mode) << j;
        }
        for (unsigned j = nb; j < na; j++) {
            read_name(&x, &a, false);
            ma |= (unsigned)matches(&a, s, n, mode) << j;
        }
        for (unsigned k = 0; k < active; k++) {
            unsigned idx = reverse ? active - 1 - k : k;
            uint32_t mask = idx ? mb : ma;
            if (!mask)
                continue;
            unsigned hits = __builtin_popcount(mask);
            if (total + hits > offset && page->used < limit) {
                Name key;
                unsigned pos = restore(first + idx, &key);
                unsigned h = 0, skip = total < offset ? offset - total : 0;
                unsigned take = min_u(hits - skip, limit - page->used);
                for (; mask; mask >>= 1) {
                    read_name(&pos, &key, false);
                    if (!(mask & 1))
                        continue;
                    unsigned rank = reverse ? hits - 1 - h : h;
                    if (rank >= skip && rank < skip + take) {
                        unsigned slot = page->used + rank - skip;
                        copy_name(&page->rows[flip ? limit - 1 - slot : slot], &key);
                    }
                    h++;
                }
                page->used += take;
            }
            total += hits;
        }
        if (expected != UINT32_MAX && (page->used == limit || total == expected))
            return expected;
    }
    return total;
}

static inline bool has(const uint8_t *s, unsigned n, uint8_t c) {
    for (unsigned i = 0; i < n; i++)
        if (s[i] == c)
            return true;
    return false;
}
static inline bool starts(const uint8_t *s, unsigned n, const char *prefix, unsigned len) {
    return n >= len && !compare(s, (const uint8_t *)prefix, len);
}
static unsigned whitespace(const uint8_t *s, unsigned n) {
    if (!n)
        return 0;
    if (s[0] == ' ' || (s[0] >= 9 && s[0] <= 13))
        return 1;
    if (n >= 2 && s[0] == 0xc2 && (s[1] == 0x85 || s[1] == 0xa0))
        return 2;
    if (n >= 3) {
        if (s[0] == 0xe1 && s[1] == 0x9a && s[2] == 0x80)
            return 3;
        if (s[0] == 0xe2 && s[1] == 0x80 &&
            ((s[2] >= 0x80 && s[2] <= 0x8a) || s[2] == 0xa8 || s[2] == 0xa9 || s[2] == 0xaf))
            return 3;
        if (s[0] == 0xe2 && s[1] == 0x81 && s[2] == 0x9f)
            return 3;
        if (s[0] == 0xe3 && s[1] == 0x80 && s[2] == 0x80)
            return 3;
    }
    return 0;
}
static size_t error(const char *text) {
    outpos = 0;
    LITERAL("error\t");
    while (*text)
        response[outpos++] = *text++;
    return outpos;
}
static void shortcuts(const uint8_t *s, unsigned n, Cursor *it) {
    if (n < 2 || n > 63 || has(s, n, '.'))
        return;
    static const uint8_t words[][4] = {
        {'.', 'c', 'o', 'm'}, {'.', 'n', 'e', 't'}, {'.', 'o', 'r', 'g'}};
    uint8_t target[67];
    __builtin_memcpy(target, s, n);
    for (unsigned i = 0; i < 3; i++) {
        __builtin_memcpy(target + n, words[i], 4);
        /* The target endings are sorted. Seek only when another block
         * can fall between this cursor and the next candidate. */
        if (it->row == count)
            return;
        int order = compare_target(&it->key, target, n + 4, false);
        if (order < 0) {
            unsigned next = it->row / stride + 1;
            if (next < blocks && (anchor[next] >> 32) <= tag(target, n + 4, false)) {
                bound(target, n + 4, false, it);
                if (it->row == count)
                    return;
                order = compare_target(&it->key, target, n + 4, false);
            } else {
                do {
                    if (++it->row == count)
                        return;
                    read_name(&it->pos, &it->key, false);
                    order = compare_target(&it->key, target, n + 4, false);
                } while (order < 0);
            }
        }
        if (!order) {
            LITERAL("\t");
            put(target, n + 4);
        }
    }
}

size_t query(size_t len, uint32_t mode, bool descending, size_t offset, size_t limit) {
    if (len > MAX_INPUT)
        return error("Try a shorter URL.");
    if (mode > SUFFIX)
        return error("Invalid search settings.");
    if (!ready)
        return error("Index unavailable.");
    uint8_t text[MAX_INPUT + 8], *s = text;
    unsigned n = 0;
    bool url = false;
    for (unsigned j = 0; j < len;) {
        unsigned k = whitespace(input + j, len - j);
        if (k) {
            if (n)
                text[n++] = ' ';
            j += k;
        } else {
            uint8_t c = input[j++];
            if (c == '/' || c == '?' || c == '#' || c == ':')
                url = true;
            text[n++] = c >= 'A' && c <= 'Z' ? c + 32 : c;
        }
    }
    __builtin_memset(text + n, 0, 8);
    while (n && s[n - 1] == ' ')
        --n;
    if (n == 1 && s[0] == '*')
        n = 0;
    if (n) {
        if (url) {
            unsigned skip = starts(s, n, "https://", 8)  ? 8
                            : starts(s, n, "http://", 7) ? 7
                            : starts(s, n, "//", 2)      ? 2
                                                         : 0;
            s += skip;
            n -= skip;
            unsigned end = 0;
            while (end < n && s[end] != '/' && s[end] != '#' && s[end] != '?')
                ++end;
            n = end;
            if (has(s, n, '@'))
                return error("Enter a URL without login details.");
            for (unsigned i = 0; i < n; i++)
                if (s[i] == ':') {
                    unsigned p = 0, j = i + 1;
                    if (j < n && s[j] == '+')
                        ++j;
                    if (j == n)
                        return error("Use a domain or an HTTP or HTTPS URL.");
                    for (; j < n; j++) {
                        if (s[j] < '0' || s[j] > '9' || (p = p * 10 + s[j] - '0') > 65535)
                            return error("Use a domain or an HTTP or HTTPS URL.");
                    }
                    n = i;
                    break;
                }
            mode = EXACT;
            while (n && s[n - 1] == '.')
                --n;
        } else if (s[0] == '*' && s[n - 1] == '*') {
            mode = CONTAINS;
            while (n && *s == '*') {
                ++s;
                --n;
            }
            while (n && s[n - 1] == '*')
                --n;
        } else if (s[0] == '*') {
            mode = SUFFIX;
            ++s;
            --n;
        } else if (s[n - 1] == '*') {
            mode = PREFIX;
            --n;
        } else if (mode == EXACT)
            while (n && s[n - 1] == '.')
                --n;
        if (starts(s, n, "www.", 4) && has(s + 4, n - 4, '.')) {
            s += 4;
            n -= 4;
        }
        bool valid = n && n <= MAX_NAME;
        for (unsigned i = 0; i < n; i++)
            valid = valid && dict.ordinal[s[i]];
        if (!valid)
            return error("Enter a domain name or part of one, without spaces.");
    }
    if (offset > count || !limit || limit > MAX_PAGE)
        return error("Invalid page.");
    Page page;
    Cursor lower;
    page.used = 0;
    unsigned total;
    if (!n) {
        total = count;
        range_page(&page, 0, total, offset, limit, descending, NULL);
    } else if (mode == EXACT) {
        bound(s, n, false, &lower);
        total = lower.key.len == n && !compare(lower.key.text, s, n);
        if (total && !offset) {
            copy_name(&page.rows[0], &lower.key);
            page.used = 1;
        }
    } else if (mode == PREFIX) {
        unsigned first = bound(s, n, false, &lower);
        total = bound(s, n, true, NULL) - first;
        range_page(&page, first, total, offset, limit, descending, &lower);
    } else
        total = scan_page(&page, s, n, mode, offset, limit, descending);
    /* Each record is at most 2 * 253 + 20 bytes. The header takes at most
     * 469 bytes with three completion links. The buffer has 56,000 bytes. */
    outpos = 0;
    integer(total);
    LITERAL("\t");
    integer(mode);
    LITERAL("\t");
    put(s, n);
    if (mode == PREFIX && total && n)
        shortcuts(s, n, &lower);
    LITERAL("\n");
    for (unsigned i = 0; i < page.used; i++)
        append_row(&page.rows[i]);
    return outpos;
}

#ifdef __wasm__
/* Optional timing in the details dialog. Prepare fresh hits outside the
 * timed interval. Each timed call goes through the normal query API.
 * A timed query asks for at most ten rows. Even with maximum-length
 * inputs, its response fits below byte 6,000. Keep the sample batch at
 * the other end of the existing response area. */
enum { SAMPLE_CAP = 32768 };
#define samples (response + sizeof(response) - SAMPLE_CAP)
_Static_assert(SAMPLE_CAP + 6000 <= sizeof(response), "sample workspace");
static unsigned sample_bytes;
unsigned sample_hits(unsigned seed) {
    sample_bytes = 0;
    if (!ready || !seed)
        return 0;
    unsigned used = 0, n = 0;
    for (; n < 1024; n++) {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        unsigned row = seed % count;
        Name key;
        unsigned pos = restore(row / stride, &key);
        for (unsigned i = 0; i <= row % stride; i++)
            read_name(&pos, &key, false);
        bool alias = starts(key.text, key.len, "www.", 4) && has(key.text + 4, key.len - 4, '.');
        unsigned length = key.len + 4 * alias;
        if (used + length + 2 > SAMPLE_CAP)
            break;
        samples[used++] = length & 255;
        samples[used++] = length >> 8;
        if (alias) {
            __builtin_memcpy(samples + used, "www.", 4);
            used += 4;
        }
        __builtin_memcpy(samples + used, key.text, key.len);
        used += key.len;
    }
    sample_bytes = used;
    return n;
}
unsigned time_hits(void) {
    unsigned hits = 0;
    for (unsigned i = 0; i < sample_bytes;) {
        if (sample_bytes - i < 2)
            return 0;
        unsigned n = samples[i] + 256u * samples[i + 1];
        i += 2;
        if (n > MAX_NAME + 4 || n > sample_bytes - i)
            return 0;
        __builtin_memcpy(input, samples + i, n);
        size_t bytes = query(n, EXACT, false, 0, 10);
        if (bytes > 2 && response[0] == '1' && response[1] == '\t')
            hits++;
        i += n;
    }
    return hits;
}
#endif

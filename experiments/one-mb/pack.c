/* Build a direct-search index with a token dictionary and a separate
 * alphabet of recurring domain endings. No shared files at query time. */
#include "codes.h"

enum { SHAPES = 1 << 19, LIMIT = 32768, MAX_TRIE = LIMIT * 8 + 2 };
typedef struct {
    unsigned keep, suffix;
} Split;
typedef struct {
    const char *text;
    unsigned uses;
} Ending;

static unsigned char symbol[128];
static const char *token[LIMIT], *tail[SUFFIX_MAX];
static unsigned ntoken, ntail;
static unsigned trie[MAX_TRIE][NCH + 1], emits[MAX_TRIE];
static unsigned final_price[TOKEN_MAX], solo_price[TOKEN_MAX], solo_trans_price[CHARS][CHARS],
    preceding;
static unsigned first_price[TOKEN_MAX], trans_price[CHARS][CHARS], specialized;
static unsigned price[LIMIT], path[MAX_NAME + 1], from[MAX_NAME + 1];
static uint32_t body_count[LIMIT], tail_count[SUFFIX_MAX];

/* Count all fragments up to 8 bytes from the unshared part in one sort.
 * Each suffix of a middle contributes one padded 64-bit key. */
typedef struct {
    uint64_t key;
    unsigned count, len;
    double score;
} Fragment;
static int rank_fragment(const void *a, const void *b) {
    const Fragment *x = a, *y = b;
    if (x->score != y->score)
        return x->score < y->score ? 1 : -1;
    return (x->key > y->key) - (x->key < y->key);
}
static void radix(uint64_t *keys, size_t n) {
    uint64_t *tmp = allocate(n, sizeof(*tmp));
    unsigned count[8][256] = {{0}};
    for (size_t i = 0; i < n; i++)
        for (unsigned j = 0; j < 8; j++)
            count[j][(keys[i] >> (8 * j)) & 255]++;
    for (unsigned j = 0; j < 8; j++) {
        uint64_t *src = j % 2 ? tmp : keys, *dst = j % 2 ? keys : tmp;
        unsigned first = 0;
        for (unsigned k = 0; k < 256; k++) {
            unsigned old = count[j][k];
            count[j][k] = first;
            first += old;
        }
        for (size_t i = 0; i < n; i++) {
            uint64_t x = src[i];
            dst[count[j][(x >> (8 * j)) & 255]++] = x;
        }
    }
    free(tmp);
}
static char strings[LIMIT][9];
static void rebuild(const Fragment *pool, unsigned size, int initial) {
    unsigned next = 2;
    ntoken = size;
    uint64_t total = 0;
    for (unsigned i = 0; i < ntoken; i++)
        total += pool[i].count;
    memset(trie, 0, sizeof(trie));
    memset(emits, 0, sizeof(emits));
    for (unsigned i = 0; i < ntoken; i++) {
        const Fragment *word = pool + i;
        unsigned v = 1;
        for (unsigned j = 0; j < word->len; j++) {
            unsigned char c = word->key >> (56 - 8 * j);
            strings[i][j] = c;
            unsigned ch = symbol[c];
            if (!trie[v][ch])
                trie[v][ch] = next++;
            v = trie[v][ch];
        }
        strings[i][word->len] = 0;
        token[i] = strings[i];
        emits[v] = i + 1;
        double bits = log2((total + 1.0) / (word->count + 0.25));
        if (initial && word->len > 1 && bits > 4.35 * word->len)
            bits = 4.35 * word->len;
        price[i] = (unsigned)lround(256 * bits);
    }
}
static Fragment *vocabulary(Row *rows, Split *splits, unsigned n) {
    for (unsigned j = 0; j < NCH; ++j)
        symbol[(int)ALPH[j]] = j + 1;
    size_t size = 0;
    for (unsigned i = 0; i < n; i++)
        size += strlen(rows[i].name + splits[i].keep) - strlen(tail[splits[i].suffix]);
    uint64_t *keys = allocate(size, sizeof(*keys));
    size_t x = 0;
    for (unsigned i = 0; i < n; i++) {
        const char *mid = rows[i].name + splits[i].keep;
        unsigned len = strlen(mid) - strlen(tail[splits[i].suffix]);
        uint64_t k = 0;
        while (len) {
            k = ((uint64_t)(unsigned char)mid[--len] << 56) | (k >> 8);
            keys[x++] = k;
        }
    }
    require(size > 0, "empty fragment dictionary");
    radix(keys, size);
    size_t used = 0, max = 8 * (size / 10 + NCH) + 2;
    Fragment *all = allocate(max, sizeof(*all));
    for (unsigned j = 1; j <= 8; j++) {
        unsigned shift = 64 - j * 8;
        uint64_t mask = UINT64_MAX << shift;
        for (size_t i = 0; i < size;) {
            size_t k = i + 1;
            uint64_t key = keys[i] & mask;
            while (k < size && (keys[k] & mask) == key)
                ++k;
            if (((key >> shift) & 255) && (j == 1 || k - i >= 10)) {
                double score = j == 1 ? 1e15 : (k - i) * (j - 1);
                all[used++] = (Fragment){key, (unsigned)(k - i), j, score};
            }
            i = k;
        }
    }
    free(keys);
    qsort(all, used, sizeof(*all), rank_fragment);
    if (used > LIMIT)
        used = LIMIT;
    rebuild(all, used, 1);
    return all;
}
static int by_string(const void *a, const void *b) {
    return strcmp(*(const char *const *)a, *(const char *const *)b);
}
static int by_gain(const void *a, const void *b) {
    const Ending *x = a, *y = b;
    uint64_t u = (strlen(x->text) - 1) * (x->uses - 2), v = (strlen(y->text) - 1) * (y->uses - 2);
    return u == v ? strcmp(x->text, y->text) : (u > v ? -1 : 1);
}

static void choose_endings(Row *rows, Split *splits, unsigned n, unsigned cap) {
    size_t size = 0;
    for (unsigned i = 0; i < n; i++)
        for (const char *s = rows[i].name + splits[i].keep; *s; s++)
            size += *s == '.';
    const char **parts = allocate(size + 1, sizeof(*parts));
    size_t k = 0;
    for (unsigned i = 0; i < n; i++)
        for (const char *s = rows[i].name + splits[i].keep; *s; s++)
            if (*s == '.')
                parts[k++] = s;
    qsort(parts, size, sizeof(*parts), by_string);
    Ending *all = allocate(size / 3 + 2, sizeof(Ending));
    size_t candidates = 0;
    for (size_t i = 0; i < size;) {
        size_t j = i + 1;
        while (j < size && !strcmp(parts[i], parts[j]))
            ++j;
        if (j - i >= 3)
            all[candidates++] = (Ending){parts[i], (unsigned)(j - i)};
        i = j;
    }
    qsort(all, candidates, sizeof(Ending), by_gain);
    ntail = 1;
    tail[0] = "";
    for (size_t j = 0; j < candidates && ntail < cap; j++)
        tail[ntail++] = all[j].text;
    qsort(tail, ntail, sizeof(tail[0]), by_string);
    free(parts);
    free(all);
    for (unsigned i = 0; i < n; i++) {
        for (const char *s = rows[i].name + splits[i].keep; *s; s++)
            if (*s == '.') {
                const char **found = bsearch(&s, tail, ntail, sizeof(tail[0]), by_string);
                if (found) {
                    splits[i].suffix = (unsigned)(found - tail);
                    break;
                }
            }
    }
}

/* Cheapest token sequence for the unshared middle of the current name. */

static unsigned block_size;
static unsigned context(unsigned i, unsigned stride, Split *splits) {
    if (i % stride == 0)
        return 0;
    unsigned k = splits[i - 1].keep;
    return k < GROUPS - 1 ? k + 1 : GROUPS - 1;
}
static unsigned shape_price[GROUPS * SHAPES], shape_base;
static int exact_parse;
static void set_base(Row *rows, Split *splits, unsigned i, unsigned k) {
    unsigned v = rows[i].value;
    unsigned flags = ((v & PORT) ? 4 : 0) | (v >> 16);
    preceding = i ? symbol[(int)rows[i - 1].name[k]] : 0;
    shape_base = context(i, block_size, splits) * SHAPES + (k << 11) + flags;
}
/* Consider all possible token counts. The cheapest body can use a
 * rare shape, so include the cost of its shape before choosing a path. */
static unsigned by_count(const char *s, unsigned length, unsigned *pieces) {
    if (!length)
        return 0;
    enum { INF = 1u << 27 };
    static unsigned cost[MAX_NAME + 1][MAX_NAME + 1], pick[MAX_NAME + 1][MAX_NAME + 1];
    cost[length][0] = 0;
    for (int i = (int)length - 1; i >= 0; i--) {
        unsigned v = 1;
        for (unsigned k = 0; k <= length - i; k++)
            cost[i][k] = INF;
        for (unsigned j = (unsigned)i; j < length; j++) {
            v = trie[v][symbol[(int)s[j]]];
            if (!v)
                break;
            if (!emits[v])
                continue;
            unsigned id = emits[v] - 1;
            unsigned bits;
            if (!i) {
                unsigned letter = symbol[(int)s[0]];
                bits = j + 1 == length ? solo_price[id] + solo_trans_price[preceding][letter]
                                       : first_price[id] + trans_price[preceding][letter];
            } else
                bits = j + 1 == length ? final_price[id] : price[id];
            for (unsigned m = 0; m < length - j; m++) {
                unsigned score = cost[j + 1][m] + bits;
                if (score < cost[i][m + 1]) {
                    cost[i][m + 1] = score;
                    pick[i][m + 1] = id;
                }
            }
        }
    }
    unsigned best = INF, count = 0;
    for (unsigned m = 1; m <= length; m++) {
        unsigned score = cost[0][m] + shape_price[shape_base + (m << 3)];
        if (score < best) {
            best = score;
            count = m;
        }
    }
    require(count != 0, "missing parse");
    unsigned pos = 0;
    for (unsigned i = 0; i < count; i++) {
        unsigned id = pick[pos][count - i];
        pieces[i] = id;
        pos += strlen(token[id]);
    }
    return count;
}

static unsigned segment(const char *s, unsigned length, unsigned *pieces) {
    if (exact_parse)
        return by_count(s, length, pieces);
    unsigned cost[MAX_NAME + 1];
    cost[length] = 0;
    for (int i = (int)length - 1; i >= 0; i--) {
        unsigned best = UINT32_MAX, v = 1;
        for (unsigned j = (unsigned)i; j < length; j++) {
            v = trie[v][symbol[(int)s[j]]];
            if (!v)
                break;
            if (emits[v]) {
                unsigned idx = emits[v] - 1;
                unsigned trial = (specialized && !i ? first_price[idx] : price[idx]) + cost[j + 1];
                if (trial < best) {
                    best = trial;
                    path[i] = idx;
                    from[i] = j + 1;
                }
            }
        }
        require(best != UINT32_MAX, "fragment dictionary lacks a character");
        cost[i] = best;
    }
    unsigned m = 0;
    for (unsigned i = 0; i < length; i = from[i])
        pieces[m++] = path[i];
    return m;
}

static void prune(Fragment *pool, unsigned goal) {
    unsigned used = 0;
    for (unsigned i = 0; i < ntoken; i++) {
        Fragment w = pool[i];
        w.count = body_count[i];
        if (!w.count && w.len > 1)
            continue;
        if (w.len == 1)
            w.score = 1e15;
        else {
            unsigned pieces[8], old = price[i], cost = 0;
            price[i] = 1000000;
            unsigned m = segment(token[i], w.len, pieces);
            price[i] = old;
            for (unsigned j = 0; j < m; j++)
                cost += price[pieces[j]];
            double gain = (double)cost - old;
            gain += 250 * (m - 1);
            w.score = w.count * (gain > 1 ? gain : 1);
        }
        pool[used++] = w;
    }
    qsort(pool, used, sizeof(*pool), rank_fragment);
    if (used > goal)
        used = goal;
    rebuild(pool, used, 0);
}

static uint32_t transitions[CHARS][CHARS], leading[TOKEN_MAX], following[TOKEN_MAX];
static Code gap[CHARS][CHARS], lead[TOKEN_MAX];
static unsigned first_letter(unsigned id) {
    return symbol[(int)token[id][0]];
}
static unsigned previous(Row *rows, unsigned i, unsigned k) {
    return i ? symbol[(int)rows[i - 1].name[k]] : 0;
}

/* Terminal fragments and www endings have different distributions.
 * Store alternate code widths in the order of the primary dictionary. */
static uint32_t www_count[SUFFIX_MAX], finals[TOKEN_MAX], solo[TOKEN_MAX];
static uint32_t solo_transitions[CHARS][CHARS];
static Code *www_codes, *final_codes;
static Code solo_gap[CHARS][CHARS], solo_lead[TOKEN_MAX];

static Code *alternate(Writer *w, const unsigned *order, const uint32_t *freq, unsigned n,
                       unsigned limit, unsigned context) {
    uint32_t sorted[TOKEN_MAX] = {0};
    for (unsigned k = 0; k < n; k++)
        sorted[k] = freq[order[k]];
    Code *ordered = limited(sorted, n, limit), *out = allocate(n, sizeof(Code));
    for (unsigned k = 0; k < n; k++) {
        out[order[k]] = ordered[k];
        item(&w->header, context, 5, ordered[k].width);
    }
    free(ordered);
    return out;
}

static void measure_tokens(Row *rows, Split *splits, unsigned n) {
    memset(transitions, 0, sizeof(transitions));
    memset(solo_transitions, 0, sizeof(solo_transitions));
    memset(solo, 0, sizeof(solo));
    memset(finals, 0, sizeof(finals));
    memset(www_count, 0, sizeof(www_count));
    memset(leading, 0, sizeof(leading));
    memset(following, 0, sizeof(following));
    for (unsigned i = 0; i < n; i++) {
        Split split = splits[i];
        unsigned pieces[MAX_NAME];
        const char *mid = rows[i].name + split.keep;
        unsigned len = (unsigned)(strlen(mid) - strlen(tail[split.suffix]));
        set_base(rows, splits, i, split.keep);
        unsigned m = segment(mid, len, pieces);
        if (rows[i].value & WWW)
            www_count[split.suffix]++;
        if (m == 1) {
            solo_transitions[previous(rows, i, split.keep)][first_letter(pieces[0])]++;
            solo[pieces[0]]++;
        }
        if (m >= 2)
            finals[pieces[m - 1]]++;
        if (m) {
            transitions[previous(rows, i, split.keep)][first_letter(pieces[0])]++;
            leading[pieces[0]]++;
            for (unsigned j = 1; j < m; j++)
                following[pieces[j]]++;
        }
    }
}

/* Store token widths in dictionary order. Each first letter has an
 * independent code. Only the first token uses the previous name. */
static void first_book(Writer *w, const unsigned *order, uint32_t transitions[CHARS][CHARS],
                       uint32_t *leading, Code gap[CHARS][CHARS], Code *lead) {
    for (unsigned i = 0; i < CHARS; i++) {
        unsigned sum = 0;
        for (unsigned j = 0; j < CHARS; j++)
            sum += transitions[i][j];
        if (sum) {
            Code *c = limited(transitions[i], CHARS, GAP_BITS);
            memcpy(gap[i], c, sizeof(gap[i]));
            free(c);
        }
        for (unsigned j = 0; j < CHARS; j++)
            item(&w->header, H_GAP, 4, gap[i][j].width);
    }
    uint32_t freq[TOKEN_MAX];
    unsigned footprint = 0;
    for (unsigned letter = 1; letter < CHARS; letter++) {
        unsigned size = 0;
        for (unsigned k = 0; k < ntoken; k++) {
            unsigned id = order[k];
            freq[k] = first_letter(id) == letter ? leading[id] : 0;
            size += freq[k] != 0;
        }
        if (!size)
            continue;
        unsigned limit = 1;
        while ((1u << limit) < size)
            limit++;
        footprint += 1u << (limit + LEAD_EXTRA);
        require(footprint <= LEADS, "first-fragment tables exceed decoder capacity");
        Code *c = limited(freq, ntoken, limit + LEAD_EXTRA);
        for (unsigned k = 0; k < ntoken; k++)
            if (freq[k])
                lead[order[k]] = c[k];
        free(c);
    }
    for (unsigned k = 0; k < ntoken; k++)
        item(&w->header, H_LEAD, 4, lead[order[k]].width);
}

static Code *shape_book(Writer *w, Row *rows, Split *splits, unsigned n, unsigned stride,
                        uint64_t *bits_out) {
    uint32_t *counts = allocate(SHAPES * GROUPS, sizeof(uint32_t));
    Code *books = allocate(SHAPES * GROUPS, sizeof(Code));
    for (unsigned i = 0; i < n; i++) {
        Split split = splits[i];
        unsigned pieces[MAX_NAME];
        const char *mid = rows[i].name + split.keep;
        unsigned len = strlen(mid) - strlen(tail[split.suffix]);
        set_base(rows, splits, i, split.keep);
        unsigned m = segment(mid, len, pieces);
        unsigned v = rows[i].value;
        unsigned id = (split.keep << 11) | (m << 3) | ((v & PORT) ? 4 : 0) | (v >> 16);
        counts[context(i, stride, splits) * SHAPES + id]++;
    }
    for (unsigned j = 0; j < GROUPS; j++) {
        uint32_t *freq = counts + SHAPES * j;
        Code *codes = limited(freq, SHAPES, SHAPE_BITS);
        book(w, codes, SHAPES, NULL, 0, NULL);
        for (unsigned k = 0; k < SHAPES; k++)
            *bits_out += (uint64_t)freq[k] * codes[k].width;
        memcpy(books + j * SHAPES, codes, SHAPES * sizeof(Code));
        free(codes);
    }
    free(counts);
    return books;
}

static void pass(Row *rows, Split *splits, unsigned n, Writer *writer, Code *shape, Code *suffix,
                 Code *body) {
    if (!writer) {
        memset(body_count, 0, sizeof(body_count));
        memset(tail_count, 0, sizeof(tail_count));
    }
    for (unsigned i = 0; i < n; i++) {
        Split split = splits[i];
        unsigned pieces[MAX_NAME];
        const char *mid = rows[i].name + split.keep;
        unsigned len = (unsigned)(strlen(mid) - strlen(tail[split.suffix]));
        set_base(rows, splits, i, split.keep);
        unsigned m = segment(mid, len, pieces);
        uint32_t v = rows[i].value;
        require(v < (1u << 18), "invalid link flags");
        unsigned id = (split.keep << 11) | (m << 3) | ((v & PORT) ? 4 : 0) | (v >> 16);
        if (writer) {
            bits(writer, shape[SHAPES * context(i, block_size, splits) + id]);
            bits(writer, (v & WWW ? www_codes : suffix)[split.suffix]);
            if (v & PORT)
                bits(writer, (Code){v & PORT, 16});
            if (m) {
                bits(writer,
                     (m == 1 ? solo_gap
                             : gap)[previous(rows, i, split.keep)][first_letter(pieces[0])]);
                bits(writer, (m == 1 ? solo_lead : lead)[pieces[0]]);
                for (unsigned j = 1; j < m; j++)
                    bits(writer, (j + 1 == m ? final_codes : body)[pieces[j]]);
            }
        } else {
            tail_count[split.suffix]++;
            for (unsigned j = 0; j < m; j++)
                body_count[pieces[j]]++;
        }
    }
}
static uint64_t cost(const uint32_t *freq, const Code *book, unsigned n) {
    uint64_t total = 0;
    for (unsigned i = 0; i < n; i++)
        total += (uint64_t)freq[i] * book[i].width;
    return total;
}

static unsigned cost_bits(unsigned freq, unsigned total) {
    return (unsigned)lround(256 * log2((total + 1.) / (freq + 0.2)));
}
static void specialize(Row *rows, Split *splits, unsigned n) {
    measure_tokens(rows, splits, n);
    unsigned total = 0, last = 0, per[CHARS] = {0}, single[CHARS] = {0};
    for (unsigned i = 0; i < ntoken; i++) {
        total += following[i] - finals[i];
        last += finals[i];
        per[first_letter(i)] += leading[i] - solo[i];
        single[first_letter(i)] += solo[i];
    }
    for (unsigned i = 0; i < CHARS; i++) {
        unsigned freq = 0, f1 = 0;
        for (unsigned j = 0; j < CHARS; j++) {
            freq += transitions[i][j] - solo_transitions[i][j];
            f1 += solo_transitions[i][j];
        }
        for (unsigned j = 0; j < CHARS; j++) {
            trans_price[i][j] = cost_bits(transitions[i][j] - solo_transitions[i][j], freq);
            solo_trans_price[i][j] = cost_bits(solo_transitions[i][j], f1);
        }
    }
    for (unsigned i = 0; i < ntoken; i++) {
        first_price[i] = cost_bits(leading[i] - solo[i], per[first_letter(i)]);
        solo_price[i] = cost_bits(solo[i], single[first_letter(i)]);
        price[i] = cost_bits(following[i] - finals[i], total);
        final_price[i] = cost_bits(finals[i], last);
    }
    specialized = 1;
}
/* Re-evaluate the split between shared bytes, fragments and ending.
 * Giving up a few shared characters can unlock a cheaper whole token. */
static void retune(Row *rows, Split *splits, unsigned n, unsigned stride) {
    static unsigned tail_price[SUFFIX_MAX], www_price[SUFFIX_MAX];
    unsigned nwww = 0;
    for (unsigned j = 0; j < ntail; j++)
        nwww += www_count[j];
    for (unsigned j = 0; j < ntail; j++) {
        tail_price[j] = cost_bits(tail_count[j] - www_count[j], n - nwww);
        www_price[j] = cost_bits(www_count[j], nwww);
    }
    for (unsigned i = 0; i < n; i++) {
        unsigned p = i ? prefix(rows[i - 1].name, rows[i].name) : 0;
        if (i % stride == 0 && p > KEY_LEN)
            p = KEY_LEN;
        const char *s = rows[i].name;
        const char *end = s + strlen(s);
        unsigned v = rows[i].value;
        unsigned best = UINT32_MAX;
        for (const char *e = end; e > s; e--) {
            if (e != end && *e != '.')
                continue;
            const char **t = bsearch(&e, tail, ntail, sizeof(tail[0]), by_string);
            if (t) {
                unsigned j = (unsigned)(t - tail);
                unsigned keep = p;
                if (keep > e - s)
                    keep = (unsigned)(e - s);
                for (unsigned drop = 0; drop <= 3 && drop <= keep; drop++) {
                    unsigned k = keep - drop;
                    unsigned pieces[MAX_NAME];
                    set_base(rows, splits, i, k);
                    unsigned m = segment(s + k, (unsigned)(e - s) - k, pieces);
                    unsigned score = shape_price[shape_base + (m << 3)] +
                                     ((v & WWW) ? www_price[j] : tail_price[j]);
                    if (m == 1)
                        score += solo_price[pieces[0]] +
                                 solo_trans_price[preceding][first_letter(pieces[0])];
                    if (m > 1) {
                        score += first_price[pieces[0]] +
                                 trans_price[preceding][first_letter(pieces[0])];
                        for (unsigned r = 1; r < m; r++)
                            score += r + 1 == m ? final_price[pieces[r]] : price[pieces[r]];
                    }
                    if (score < best) {
                        best = score;
                        splits[i] = (Split){k, j};
                    }
                }
            }
        }
    }
}

/* Estimate shape costs with the current segmentation before choosing
 * the next split. A shape describes the shared length, fragment count
 * and link flags. Each previous-prefix group has its own probabilities. */
static void train_shapes(Row *rows, Split *splits, unsigned n) {
    static unsigned hist[GROUPS * SHAPES];
    unsigned total[GROUPS] = {0};
    memset(hist, 0, sizeof(hist));
    for (unsigned i = 0; i < n; i++) {
        set_base(rows, splits, i, splits[i].keep);
        unsigned pieces[MAX_NAME];
        char *mid = rows[i].name + splits[i].keep;
        unsigned len = strlen(mid) - strlen(tail[splits[i].suffix]);
        unsigned m = segment(mid, len, pieces);
        hist[shape_base + (m << 3)]++;
        total[shape_base / SHAPES]++;
    }
    for (unsigned j = 0; j < SHAPES * GROUPS; j++) {
        double z = log2((total[j / SHAPES] + 1.) / (hist[j] + 0.1));
        /* A cap on the estimate lets rare splits compete during training. */
        if (z > 12)
            z = 12;
        shape_price[j] = lround(256 * z);
    }
    exact_parse = 1;
}

int main(int argc, char **argv) {
    require(argc == 3 || argc == 4, "pack sorted-crux.tsv output.cdx [stride]");
    unsigned stride = argc == 4 ? decimal(argv[3], BLOCK_LIMIT) : BLOCK_LIMIT;
    require(stride > 0, "zero block stride");
    unsigned cap = SUFFIX_MAX;
    block_size = stride;

    uint32_t n = 0;
    Row *rows = load_rows(argv[1], &n);

    Split *splits = allocate(n, sizeof(Split));
    /* Every block can recover its first shared bytes from the in-memory
     * anchor. Avoid repeating the entire first hostname of each block. */
    for (unsigned i = 1; i < n; i++) {
        unsigned p = prefix(rows[i - 1].name, rows[i].name);
        if (i % stride == 0 && p > KEY_LEN)
            p = KEY_LEN;
        splits[i].keep = p;
    }
    choose_endings(rows, splits, n, cap);
    size_t tail_bytes = 1;
    for (unsigned i = 0; i < ntail; i++)
        tail_bytes += 1 + strlen(tail[i]);
    require(tail_bytes + 8 <= TAIL_BYTES, "ending dictionary exceeds decoder capacity");
    Fragment *pool = vocabulary(rows, splits, n);
    unsigned budget = TOKEN_MAX;

    unsigned goals[] = {24576, 14336, budget, budget, budget};
    for (unsigned j = 0; j < sizeof(goals) / sizeof(goals[0]); j++) {
        pass(rows, splits, n, NULL, NULL, NULL, NULL);
        prune(pool, goals[j]);
    }
    free(pool);
    pass(rows, splits, n, NULL, NULL, NULL, NULL);
    /* Use the same six training rounds for reproducible offline builds. */
    for (unsigned r = 0; r < 6; r++) {
        specialize(rows, splits, n);
        train_shapes(rows, splits, n);
        retune(rows, splits, n, stride);
        pass(rows, splits, n, NULL, NULL, NULL, NULL);
    }
    measure_tokens(rows, splits, n);
    uint32_t regular[TOKEN_MAX], regular_tail[SUFFIX_MAX];
    unsigned order[TOKEN_MAX], tail_order[SUFFIX_MAX];
    for (unsigned i = 0; i < ntoken; i++) {
        following[i] -= finals[i];
        leading[i] -= solo[i];
        regular[i] = following[i] ? following[i] : 1;
    }
    for (unsigned i = 0; i < CHARS; i++)
        for (unsigned j = 0; j < CHARS; j++)
            transitions[i][j] -= solo_transitions[i][j];
    for (unsigned i = 0; i < ntail; i++) {
        tail_count[i] -= www_count[i];
        regular_tail[i] = tail_count[i] ? tail_count[i] : 1;
    }
    Code *b = limited(regular_tail, ntail, END_BITS), *c = huffman(regular, ntoken);
    Writer w = {.fp = open_file(argv[2], "wb"), .checksum = 2166136261u};
    number(&w, CDX_MAGIC, 4); /* CDX7 */
    number(&w, n, 4);
    byte(&w, stride);
    w.header.high = UINT32_MAX;
    w.header.emit = send_header;
    w.header.sink = &w;
    uint64_t shapebits = 0;
    Code *a = shape_book(&w, rows, splits, n, stride, &shapebits);
    book(&w, b, ntail, tail, 1, tail_order);
    book(&w, c, ntoken, token, 0, order);
    www_codes = alternate(&w, tail_order, www_count, ntail, END_BITS, H_END);
    final_codes = alternate(&w, order, finals, ntoken, MAX_BITS, H_FINAL);
    first_book(&w, order, transitions, leading, gap, lead);
    first_book(&w, order, solo_transitions, solo, solo_gap, solo_lead);
    for (unsigned j = 0; j < 4; j++) {
        byte(&w, w.header.low >> 24);
        w.header.low <<= 8;
    }
    long header = ftell(w.fp);
    pass(rows, splits, n, &w, a, b, c);
    align_bytes(&w);
    for (int i = 0; i < 8; i++)
        byte(&w, 0);
    number(&w, w.checksum, 4);
    uint64_t bodybits = cost(leading, lead, ntoken) + cost(following, c, ntoken);
    for (unsigned i = 0; i < CHARS; i++)
        bodybits += cost(transitions[i], gap[i], CHARS);
    bodybits += cost(solo, solo_lead, ntoken) + cost(finals, final_codes, ntoken);
    for (unsigned i = 0; i < CHARS; i++)
        bodybits += cost(solo_transitions[i], solo_gap[i], CHARS);
    long bytes = ftell(w.fp);
    require(!ferror(w.fp) && !fclose(w.fp), "writing index");
    printf("stride=%u tails=%u header=%ld shape=%.0f suffix=%.0f body=%.0f bytes=%ld\n", stride,
           ntail, header, shapebits / 8.,
           (cost(tail_count, b, ntail) + cost(www_count, www_codes, ntail)) / 8., bodybits / 8.,
           bytes);

    free(www_codes);
    free(final_codes);
    free(splits);
    free(a);
    free(b);
    free(c);
    release_rows(rows, n);
    return 0;
}

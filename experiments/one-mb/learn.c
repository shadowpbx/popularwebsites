/* Binary range coder and adaptive character model. This is a separate archive experiment. */
#include "model.h"

typedef struct {
    uint64_t tail;
    uint32_t classes, lead, word, len;
} History;
static uint8_t code[256];

static void push(History *h, unsigned c) {
    unsigned x = code[c];
    h->tail = h->tail * 64 + x;
    h->classes = h->classes * 4 + (c == '.' ? 0 : c == '-' || c == '_' ? 1 : c <= '9' ? 2 : 3);
    h->word = c == '.' ? 0 : h->word + 1;
    if (h->len < 4)
        h->lead = h->lead * 64 + x;
    ++h->len;
}
static void make_ctx(uint32_t *ctx, History h, unsigned feature, unsigned stage) {
    uint64_t t = h.tail;
    ctx[0] = 0;
    ctx[1] = t & 63;
    ctx[2] = t & 4095;
    ctx[3] = t & 262143;
    ctx[4] = t & 16777215;
    ctx[5] = t & 1073741823;
    ctx[6] = (uint32_t)(t ^ ((t >> 32) & 1023));
    ctx[7] = (uint32_t)(t ^ (t >> 32));
    ctx[8] = h.classes & 4095;
    ctx[9] = feature;
    ctx[10] = ((t & 4095) << 8) | (h.word > 15 ? 15 : h.word);
    ctx[11] = (h.lead * 127) ^ ((t & 63) * 7) ^ stage;
}

static void names(FILE *fp, int read, Row *rows, unsigned n, unsigned bits, unsigned mode) {
    Model *m = model_new(bits);
    Range range = start(fp, read);
    char prev[256] = {0}, cur[256] = {0};
    unsigned len = 0, old_drop = 0, old_add = 0, old_shared = 0;
    uint32_t ctx[INPUTS] = {0};
    for (unsigned i = 0; i < n; i++) {
        const char *s = read ? "" : rows[i].name;
        unsigned shared = read ? 0 : prefix(prev, s);
        History context = {0};
        for (unsigned j = 0; j < len; ++j)
            push(&context, (uint8_t)prev[j]);
        make_ctx(ctx, context, old_drop, old_add);
        ctx[1] = len;
        ctx[2] = old_shared;
        ctx[3] = old_add;
        ctx[4] = old_add * 256 + old_drop;
        ctx[5] = len * 256 + old_drop;
        ctx[6] = len * 256 + old_shared;
        ctx[7] = context.lead;
        ctx[9] = context.word;
        unsigned match = sym(m, &range, mode & 2 ? shared : len - shared, 8, 0, ctx, len / 4);
        require(match <= len, "invalid common prefix");
        shared = mode & 2 ? match : len - match;
        unsigned drop = len - shared;
        memcpy(cur, prev, shared);
        History h = {0};
        for (unsigned j = 0; j < shared; j++)
            push(&h, (uint8_t)cur[j]);
        unsigned after = code[(uint8_t)prev[shared]];
        unsigned newlen = shared;
        while (1) {
            unsigned first = newlen == shared;
            unsigned x = read ? 0 : code[(uint8_t)s[newlen]];
            make_ctx(ctx, h, first ? after : (newlen - shared), newlen);
            if (first) {
                ctx[7] = after;
                ctx[8] = (after << 8) | drop;
                ctx[9] = (after << 8) | h.word;
                ctx[10] = (after << 6) | (h.tail & 63);
            }
            unsigned base = first ? after + 1 : 0;
            x = base + sym(m, &range, read ? 0 : x - base, 6, first ? 1 : 2, ctx,
                           first ? after : (h.word > 10 ? 11 : h.word));
            if (x == 0)
                break;
            require(x <= NCH && newlen < MAX_NAME, "invalid decoded character");
            cur[newlen++] = ALPH[x - 1];
            push(&h, (uint8_t)ALPH[x - 1]);
        }
        cur[newlen] = 0;
        require(strcmp(cur, prev) > 0, "out of order");
        if (read) {
            rows[i].name = strdup(cur);
            require(rows[i].name != NULL, "out of memory");
        } else
            require(!strcmp(cur, s), "internal model mismatch");
        old_add = newlen - shared;
        old_drop = drop;
        old_shared = shared;
        memcpy(prev, cur, newlen + 1);
        len = newlen;
    }
    finish(&range);
    free(m->table);
    free(m);
}

/* For Tranco, the next rank is its position among the unused ranks. */
static void ranks(FILE *fp, int read, Row *rows, unsigned n) {
    Range r = start(fp, read);
    unsigned *tree = allocate(n + 1, sizeof(unsigned));
    for (unsigned i = 1; i <= n; i++)
        tree[i] = i & -i;
    for (unsigned i = 0; i < n; i++) {
        unsigned v = rows[i].value, rem = 0;
        if (!read) {
            require(v > 0 && v <= n, "bad rank");
            for (unsigned k = v - 1; k; k -= k & -k)
                rem += tree[k];
        }
        rem = uniform(&r, rem, n - i);
        if (read) {
            unsigned k = 0;
            for (unsigned step = 1u << 19; step; step >>= 1) {
                if (k + step <= n && tree[k + step] <= rem) {
                    k += step;
                    rem -= tree[k];
                }
            }
            require(k < n, "rank outside range");
            rows[i].value = v = k + 1;
        }
        for (unsigned j = v; j <= n; j += j & -j)
            --tree[j];
    }
    finish(&r);
    free(tree);
}

static void links(FILE *fp, int read, Row *rows, unsigned n, int reverse_order) {
    Range r = start(fp, read);
    Model *m = model_new(18);
    uint32_t ctx[INPUTS];
    for (unsigned i = 0; i < n; i++) {
        const char *s = rows[i].name;
        size_t len = strlen(s);
        History h = {0};
        unsigned dots = 0;
        for (unsigned j = 0; j < len; j++) {
            unsigned char c = s[reverse_order ? j : len - 1 - j];
            push(&h, c);
            dots += c == '.';
        }
        uint32_t v = rows[i].value;
        make_ctx(ctx, h, dots, len);
        ctx[1] = dots;
        ctx[2] = h.lead;
        ctx[3] = h.lead * 13 + dots;
        ctx[4] = (h.lead & 4095) * 37 + dots;
        ctx[5] = h.word;
        unsigned flags = ((v >> 16) & 3) | ((v & PORT) ? 4 : 0);
        flags = sym(m, &r, flags, 3, 3, ctx, dots);
        unsigned port = flags & 4 ? uniform(&r, v & PORT, 65536) : 0;
        rows[i].value = ((flags & 3) << 16) | port;
    }
    finish(&r);
    free(m->table);
    free(m);
}

int main(int argc, char **argv) {
    int read = argc == 4 && !strcmp(argv[1], "unpack");
    require(read || (argc == 7 && !strcmp(argv[1], "pack")),
            "learn pack crux|tranco sorted.tsv file.model log2_slots order | learn unpack "
            "file.model sorted.tsv");
    double t = seconds();
    for (unsigned i = 0; i < NCH; i++)
        code[(uint8_t)ALPH[i]] = i + 1;
    FILE *fp = open_file(read ? argv[2] : argv[4], read ? "rb" : "wb");
    unsigned bits, mode, crux;
    uint32_t n;
    Row *rows;
    if (read) {
        char head[4];
        require(fread(head, 1, 4, fp) == 4 && !memcmp(head, "LM02", 4), "bad signature");
        crux = get_octet(fp);
        bits = get_octet(fp);
        mode = get_octet(fp);
        n = 0;
        for (unsigned j = 0; j < 4; j++)
            n |= get_octet(fp) << (8 * j);
        require(crux <= 1 && n && n <= MAX_ROWS && mode <= 3, "invalid model header");
        rows = allocate(n, sizeof(Row));
    } else {
        crux = !strcmp(argv[2], "crux");
        require(crux || !strcmp(argv[2], "tranco"), "unknown data");
        bits = decimal(argv[5], 26);
        mode = decimal(argv[6], 3);
        rows = load_rows(argv[3], &n);
        fwrite("LM02", 1, 4, fp);
        putc(crux, fp);
        putc(bits, fp);
        putc(mode, fp);
        for (unsigned j = 0; j < 4; j++)
            putc((n >> (8 * j)) & 255, fp);
        if (mode & 1) {
            for (unsigned i = 0; i < n; i++)
                reverse(rows[i].name);
            qsort(rows, n, sizeof(Row), cmp_rows);
        }
    }
    names(fp, read, rows, n, bits, mode);
    long keylen = ftell(fp);
    if (crux)
        links(fp, read, rows, n, mode & 1);
    else
        ranks(fp, read, rows, n);
    long bytes = ftell(fp);
    if (read)
        require(getc(fp) == EOF, "trailing bytes");
    require(!fclose(fp), "I/O error");
    if (read) {
        if (mode & 1) {
            for (unsigned i = 0; i < n; i++)
                reverse(rows[i].name);
            qsort(rows, n, sizeof(Row), cmp_rows);
        }
        FILE *dst = open_file(argv[3], "wb");
        write_rows(dst, rows, n);
        require(!fclose(dst), "output failure");
    }
    release_rows(rows, n);
    fprintf(stderr, "%s %s table=%u mode=%u header+names=%ld metadata=%ld total=%ld %.2f seconds\n",
            argv[1], crux ? "crux" : "tranco", bits, mode, keylen, bytes - keylen, bytes,
            seconds() - t);
    return 0;
}

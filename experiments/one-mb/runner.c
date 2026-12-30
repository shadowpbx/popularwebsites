/* Query, verify and time either the C index or the original Rust index.
 * The two binaries use the same browser API, including URL construction. */
#include "search.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <sys/resource.h>

static unsigned rows;
static void insist(bool good, const char *msg) {
    if (!good) {
        fprintf(stderr, "Error: %s\n", msg);
        exit(1);
    }
}
static double now(void) {
    struct timespec ts;
    insist(clock_gettime(CLOCK_MONOTONIC, &ts) == 0, "clock");
    return ts.tv_sec + ts.tv_nsec * 1e-9;
}
static size_t open_file(const char *file) {
    FILE *fp = fopen(file, "rb");
    insist(fp && !fseek(fp, 0, SEEK_END), "open index");
    long size = ftell(fp);
    insist(size > 0, "empty index");
    rewind(fp);
    uint8_t *data = allocate(size);
    insist(data && fread(data, 1, size, fp) == (size_t)size && !fclose(fp), "read index");
    rows = open_index();
    insist(rows > 0 && origins() == 1000000, "invalid index");
    return size;
}
static size_t request(const char *s, size_t n, unsigned mode, bool rev, unsigned offset,
                      unsigned limit) {
    if (n <= 8192)
        memcpy(query_buffer(), s, n);
    return query(n, mode, rev, offset, limit);
}
static void print_reply(const char *s, unsigned mode, bool rev, unsigned offset, unsigned limit) {
    size_t bytes = request(s, strlen(s), mode, rev, offset, limit);
    insist(bytes && fwrite(response_buffer(), 1, bytes, stdout) == bytes, "print response");
    if (response_buffer()[bytes - 1] != '\n')
        puts("");
}

/* Build every expected search row from an independent normalized TSV.
 * This also tests the URL selected when several origins share a name. */
static void verify(const char *path, bool exact) {
    FILE *fp = fopen(path, "r");
    insist(fp != NULL, "open reference");
    char line[320], url[300], target[330], reply[900], result[56001], *cursor = NULL;
    for (unsigned i = 0; i < rows; i++) {
        insist(fgets(line, sizeof(line), fp) != NULL, "short reference");
        char *tab = strchr(line, '\t');
        insist(tab != NULL, "expected tab-separated reference");
        *tab++ = 0;
        unsigned v = strtoul(tab, NULL, 10);
        size_t n = strlen(line);
        insist(n > 0 && n <= 253 && v < (1u << 18), "invalid reference");
        int m = snprintf(url, sizeof(url), "%s%s%s", (v & 131072) ? "http://" : "https://",
                         (v & 65536) ? "www." : "", line);
        if (v & 65535)
            snprintf(url + m, sizeof(url) - m, ":%u", v & 65535);
        if (exact) {
            bool www = !strncmp(line, "www.", 4) && strchr(line + 4, '.');
            snprintf(target, sizeof(target), "%s%s", www ? "www." : "", line);
            size_t bytes = request(target, strlen(target), 1, false, 0, 10);
            int expected = snprintf(reply, sizeof(reply), "1\t1\t%s\n%s\t%s\n", line, line, url);
            if (expected < 0 || bytes != (size_t)expected ||
                memcmp(reply, response_buffer(), bytes)) {
                fprintf(stderr, "Exact mismatch %u, expected %s, got %.*s\n", i, reply, (int)bytes,
                        response_buffer());
                exit(1);
            }
        } else {
            if (i % 100 == 0) {
                size_t bytes = request("", 0, 0, false, i, 100);
                insist(bytes < sizeof(result), "oversized response");
                memcpy(result, response_buffer(), bytes);
                result[bytes] = 0;
                int h = snprintf(reply, sizeof(reply), "%u\t0\t\n", rows);
                insist(h > 0 && !strncmp(result, reply, h), "wrong page header");
                cursor = result + h;
            }
            int bytes = snprintf(reply, sizeof(reply), "%s\t%s\n", line, url);
            insist(bytes > 0 && !strncmp(cursor, reply, bytes), "page mismatch");
            cursor += bytes;
            if (i % 100 == 99 || i + 1 == rows)
                insist(!*cursor, "trailing data on page");
        }
    }
    insist(getc(fp) == EOF && !ferror(fp), "extra reference data");
    fclose(fp);
    fprintf(stderr, "%u %s verified against reference\n", rows,
            exact ? "exact lookups" : "names and URLs");
}

/* Emit a prefix response for every input row. Including the first label
 * exercises .com, .net and .org suggestions across block boundaries. */
static void prefixes(const char *path) {
    FILE *fp = fopen(path, "r");
    insist(fp != NULL, "open reference");
    char line[320];
    for (unsigned i = 0; i < rows; i++) {
        insist(fgets(line, sizeof(line), fp) != NULL, "missing prefix input");
        size_t n = strcspn(line, ".\t");
        insist(n && n <= 63 && line[n] == '.', "expected a hostname");
        line[n] = 0;
        print_reply(line, 0, (i & 1) != 0, i % 3 == 0, 1);
    }
    insist(getc(fp) == EOF && !ferror(fp), "extra prefix inputs");
    fclose(fp);
}

static unsigned random_u32(void) {
    static uint32_t x = 0x12398765;
    x ^= x << 13;
    x ^= x >> 17;
    x ^= x << 5;
    return x;
}
enum { SAMPLES = 32768 };
typedef struct {
    unsigned offset, length;
} Sample;
typedef struct {
    Sample index[SAMPLES];
    char pool[1100000];
} Samples;

static Samples *collect(const char *path) {
    Samples *samples = malloc(sizeof(*samples));
    FILE *fp = fopen(path, "r");
    insist(fp && samples && rows >= SAMPLES, "open sample set");
    char line[320];
    unsigned used = 0, i = 0;
    for (unsigned j = 0; j < rows; j++) {
        insist(fgets(line, sizeof(line), fp) != NULL, "short sample set");
        if (i >= SAMPLES || (uint64_t)i * rows / SAMPLES != j)
            continue;
        size_t n = strcspn(line, "\t");
        insist(n > 0 && n <= 240 && used + n + 9 <= sizeof(samples->pool), "invalid sample");
        samples->index[i++] = (Sample){used, (unsigned)n};
        memcpy(samples->pool + used, line, n);
        memcpy(samples->pool + used + n, ".invalid", 9);
        used += n + 9;
    }
    fclose(fp);
    insist(i == SAMPLES, "collecting test data");
    for (unsigned j = i; j > 1; j--) {
        unsigned k = random_u32() % j;
        Sample x = samples->index[k];
        samples->index[k] = samples->index[j - 1];
        samples->index[j - 1] = x;
    }
    return samples;
}

static void probes(Samples *src) {
    const char *cases[] = {"",
                           "*",
                           "*.co.uk",
                           "*pedia*",
                           "FACEBOOK",
                           "WWW.COM",
                           "https://www.github.com/features",
                           "  https://WWW.Example.org:443/hey#hi ",
                           "www.google.com:8443",
                           "a***",
                           "*.*",
                           "..",
                           "**",
                           " www.com. ",
                           "ftp://abc.com",
                           "https://u@x.net/",
                           "we b",
                           "x*y",
                           "x:70000",
                           "www.",
                           "0",
                           "z",
                           "zzzzzzzzzzz",
                           "a_",
                           "-",
                           "xn--",
                           "github.com.",
                           "..com/",
                           "goo*",
                           "//example.org",
                           "GOOGLE",
                           "github",
                           "*.com",
                           "*a*",
                           "*.nonexistent",
                           "*web*",
                           "*goog*",
                           "*google.com",
                           "https://www.www.com",
                           "\xc2\xa0Google.COM\xe3\x80\x80"};
    for (unsigned i = 0; i < sizeof(cases) / sizeof(cases[0]); i++) {
        for (unsigned j = 0; j < 2; j++) {
            unsigned skip = (i % 4 == 0) ? 0 : j * 37;
            print_reply(cases[i], j, j != 0, skip, 29);
        }
    }
    for (unsigned i = 0; i < 8192; i++) {
        Sample a = src->index[i];
        char word[300];
        unsigned n = 1 + random_u32() % a.length;
        if (i % 3 == 1)
            n = a.length;
        if (i % 3 == 2)
            n += 1;
        memcpy(word, src->pool + a.offset, n);
        word[n] = 0;
        unsigned limit = 1 + random_u32() % 20;
        unsigned offset = random_u32() % 15;
        print_reply(word, i % 3 == 1, (i & 1) != 0, offset, limit);
    }
    for (unsigned i = 0; i < 8; i++) {
        unsigned offset = (i / 2) * 100001;
        print_reply("com", 3, i & 1, offset, 100);
        print_reply("e", 2, i & 1, offset, 100);
    }
    /* The middle, last full page, partial page and end of cached results. */
    const unsigned total[] = {9812, 665501};
    for (unsigned i = 0; i < 2; i++) {
        unsigned n = total[i];
        unsigned offsets[] = {n / 2 - 50, n / 2, n - 101, n - 100, n - 12, n - 1, n, n + 1};
        for (unsigned j = 0; j < sizeof(offsets) / sizeof(offsets[0]); j++)
            for (unsigned rev = 0; rev < 2; rev++)
                print_reply(i ? "e" : ".co.uk", i ? 2 : 3, rev, offsets[j], 100);
    }
    print_reply("a", 4, 0, 0, 10);
    print_reply("a", 0, 0, 0, 101);
    print_reply("a", 0, 0, rows + 1, 1);
    char long_query[8194];
    memset(long_query, 'a', sizeof(long_query));
    long_query[8193] = 0;
    print_reply(long_query, 0, 0, 0, 10);
    long_query[8192] = 0;
    print_reply(long_query, 0, 0, 0, 10);
}

static void bench(Samples *src, unsigned rounds) {
    /* Warm once, then time batches. This includes copying the term into
     * the shared API buffer and formatting the matches for the page. */
    const char *names[] = {"hit",    "miss", "prefix", "page",   "contains",
                           "suffix", "end",  "absent", "common", "deep"};
    for (unsigned round = 0; round <= rounds; round++) {
        for (unsigned mode = 0; mode < 10; mode++) {
            size_t bytes = 0;
            unsigned reps = mode < 4 ? SAMPLES : 1;
            double start = now();
            for (unsigned j = 0; j < reps; j++) {
                Sample a = src->index[(j + round * 991) % SAMPLES];
                const char *s = src->pool + a.offset;
                switch (mode) {
                case 0:
                    bytes += request(s, a.length, 1, false, 0, 10);
                    break;
                case 1:
                    bytes += request(s, a.length + 8, 1, false, 0, 10);
                    break;
                case 2:
                    bytes += request(s, a.length < 3 ? a.length : 3, 0, false, 0, 10);
                    break;
                case 3:
                    bytes += request("", 0, 0, j & 1, a.offset % rows, 10);
                    break;
                case 4:
                    bytes += request("pedia", 5, 2, false, 0, 10);
                    break;
                case 5:
                    bytes += request(".co.uk", 6, 3, false, 0, 10);
                    break;
                case 6:
                    bytes += request("com", 3, 3, false, 0, 10);
                    break;
                case 7:
                    bytes += request("zzzznonexistentzz", 17, 2, false, 0, 10);
                    break;
                case 8:
                    bytes += request("e", 1, 2, false, 0, 10);
                    break;
                case 9:
                    bytes += request(".co.uk", 6, 3, true, 9800, 100);
                    break;
                }
            }
            double us = (now() - start) * 1e6 / reps;
            if (round)
                printf("%s %u %.6f %zu\n", names[mode], round, us, bytes);
        }
    }
}
int main(int argc, char **argv) {
    insist(argc >= 3,
           "runner INDEX stats | find TERM [MODE] | verify|exact|prefixes|probes REFERENCE | "
           "bench REFERENCE [ROUNDS]");
    double t = now();
    size_t bytes = open_file(argv[1]);
    fprintf(stderr, "open %.3f ms, rows %u, file %zu, directory %zu, total %zu\n",
            (now() - t) * 1e3, rows, bytes, directory_size(), bytes + directory_size());
    if (!strcmp(argv[2], "stats")) {
        print_reply("facebook.com", 1, false, 0, 10);
        print_reply("goo", 0, false, 0, 10);
        print_reply("*pedia*", 0, false, 0, 10);
        print_reply("*.co.uk", 0, true, 0, 10);
    } else {
        insist(argc >= 4, "missing search term or reference");
        if (!strcmp(argv[2], "find"))
            print_reply(argv[3], argc > 4 ? strtoul(argv[4], NULL, 10) : 0, false, 0, 10);
        else if (!strcmp(argv[2], "verify"))
            verify(argv[3], false);
        else if (!strcmp(argv[2], "exact"))
            verify(argv[3], true);
        else if (!strcmp(argv[2], "prefixes"))
            prefixes(argv[3]);
        else {
            Samples *src = collect(argv[3]);
            if (!strcmp(argv[2], "probes"))
                probes(src);
            else if (!strcmp(argv[2], "bench"))
                bench(src, argc > 4 ? strtoul(argv[4], NULL, 10) : 7);
            else
                insist(false, "unknown runner command");
            free(src);
        }
    }
    struct rusage ru;
    if (!getrusage(RUSAGE_SELF, &ru))
        fprintf(stderr, "peak %ld KiB\n", ru.ru_maxrss);
    insist(!fflush(stdout) && !ferror(stdout), "output failure");
    return 0;
}

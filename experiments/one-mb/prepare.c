/* Derive the same information the shipped search indexes contain.
 * Input comes from a local CSV on stdin. STDOUT is the comparison format. */
#include "rows.h"

static uint32_t preference(uint32_t metadata) {
    return ((metadata & HTTP) << 1) | ((metadata & PORT) ? 1u << 17 : 0) |
           (metadata & (WWW | PORT));
}
static int compare(const void *a, const void *b) {
    int order = cmp_rows(a, b);
    if (order)
        return order;
    uint32_t i = preference(((const Row *)a)->value);
    uint32_t j = preference(((const Row *)b)->value);
    return (i > j) - (i < j);
}

static void stats(const char *label, Row *rows, uint32_t n) {
    size_t bytes = 0, common = 0, digits = 0, resets = 0;
    unsigned max_len = 0;
    const char *prev = "";
    for (uint32_t i = 0; i < n; i++) {
        const char *s = rows[i].name;
        size_t l = strlen(s), p = prefix(s, prev);
        if (l > max_len)
            max_len = l;
        bytes += l;
        common += p;
        if (i % 16 == 0)
            resets += p;
        for (size_t j = p; j < l; ++j)
            digits += s[j] >= '0' && s[j] <= '9';
        prev = s;
    }
    fprintf(stderr,
            "%s: names %u, characters %zu, max %u, changed %zu, digits in changes %zu, repeated at "
            "16-name boundaries %zu\n",
            label, n, bytes, max_len, bytes - common, digits, resets);
}

int main(int argc, char **argv) {
    require(argc == 2 && (!strcmp(argv[1], "crux") || !strcmp(argv[1], "tranco")),
            "prepare crux|tranco");
    int crux = !strcmp(argv[1], "crux");
    Row *list = allocate(MAX_ROWS, sizeof(Row));
    char line[320];
    uint32_t n = 0;
    if (crux)
        require(fgets(line, sizeof(line), stdin) && !strcmp(line, "origin,rank\n"), "CrUX header");
    while (fgets(line, sizeof(line), stdin)) {
        char *p = strchr(line, ',');
        require(n < MAX_ROWS && p && strchr(line, '\n'), "unsupported CSV");
        line[strcspn(line, "\r\n")] = 0;
        *p++ = 0;
        char *name = p;
        uint32_t v = 0;
        if (crux) {
            require(decimal(p, MAX_ROWS) > 0, "invalid group");
            name = line;
            if (!strncmp(name, "https://", 8))
                name += 8;
            else {
                require(!strncmp(name, "http://", 7), "invalid HTTP origin");
                name += 7;
                v = HTTP;
            }
            p = strchr(name, ':');
            if (p) {
                *p++ = 0;
                unsigned port = decimal(p, PORT);
                require(port != 0, "invalid port");
                v |= port;
            }
            if (!strncmp(name, "www.", 4) && strchr(name + 4, '.')) {
                v |= WWW;
                name += 4;
            }
        } else {
            v = decimal(line, MAX_ROWS);
            require(v == n + 1, "Tranco rank order");
        }
        require(valid_name(name), "nonstandard hostname");
        list[n].name = strdup(name);
        require(list[n].name != NULL, "allocation failed");
        list[n++].value = v;
    }
    require(n == MAX_ROWS && !ferror(stdin), "incomplete source");
    qsort(list, n, sizeof(Row), compare);
    uint32_t unique = 0, www = 0, http = 0, ports = 0;
    for (uint32_t i = 0; i < n; i++) {
        if (unique && !strcmp(list[unique - 1].name, list[i].name)) {
            require(crux, "duplicate Tranco domain");
            free(list[i].name);
            continue;
        }
        uint32_t v = list[i].value;
        www += !!(v & WWW);
        http += !!(v & HTTP);
        ports += !!(v & PORT);
        list[unique++] = list[i];
    }
    if (crux)
        fprintf(stderr, "CrUX: %u www, %u HTTP, %u non-default ports\n", www, http, ports);
    else
        fprintf(stderr, "Uniform permutation comparison: %.0f bits, %.0f bytes\n",
                lgamma(n + 1) / log(2), ceil(lgamma(n + 1) / log(2) / 8));
    write_rows(stdout, list, unique);
    stats("forward", list, unique);
    for (uint32_t i = 0; i < unique; i++)
        reverse(list[i].name);
    qsort(list, unique, sizeof(Row), compare);
    stats("reverse", list, unique);
    release_rows(list, unique);
    return 0;
}

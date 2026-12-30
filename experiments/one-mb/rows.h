/* Shared, checked I/O for the domain compression experiments. */
#ifndef DOMAIN_ROWS_H
#define DOMAIN_ROWS_H
#include "format.h"
#include <errno.h>
#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

#define MAX_ROWS 1000000u
#define NCH (sizeof(ALPH) - 1)
#define WWW 65536u
#define HTTP 131072u
#define PORT 65535u

typedef struct {
    char *name;
    uint32_t value; /* CrUX: HTTP and www flags plus port. Tranco: rank. */
} Row;

static inline void require(int ok, const char *reason) {
    if (!ok) {
        fprintf(stderr, "Error: %s\n", reason);
        exit(1);
    }
}
static inline void *allocate(size_t n, size_t stride) {
    void *p = calloc(n, stride);
    require(p != NULL, "allocation failed");
    return p;
}
static inline FILE *open_file(const char *path, const char *mode) {
    FILE *fp = fopen(path, mode);
    if (!fp) {
        perror(path);
        exit(1);
    }
    return fp;
}
static inline double seconds(void) {
    struct timespec ts;
    require(!clock_gettime(CLOCK_MONOTONIC, &ts), "monotonic clock unavailable");
    return ts.tv_sec + ts.tv_nsec * 1e-9;
}
static inline uint32_t decimal(const char *s, uint32_t cap) {
    char *end;
    errno = 0;
    unsigned long x = strtoul(s, &end, 10);
    require(!errno && *s >= '0' && *s <= '9' && !*end && x <= cap, "invalid integer");
    return (uint32_t)x;
}
static inline size_t prefix(const char *a, const char *b) {
    size_t i = 0;
    while (a[i] && a[i] == b[i])
        ++i;
    return i;
}
static inline void reverse(char *name) {
    size_t n = strlen(name);
    for (size_t i = 0; i < n / 2; ++i) {
        char t = name[i];
        name[i] = name[n - i - 1];
        name[n - i - 1] = t;
    }
}
static inline int cmp_rows(const void *a, const void *b) {
    return strcmp(((const Row *)a)->name, ((const Row *)b)->name);
}
static inline int valid_name(const char *s) {
    size_t n = strlen(s);
    return n > 0 && n <= MAX_NAME && strspn(s, ALPH) == n;
}
static inline Row *load_rows(const char *path, uint32_t *count) {
    FILE *fp = open_file(path, "rb");
    Row *rows = allocate(MAX_ROWS, sizeof(Row));
    uint32_t n = 0;
    char line[300];
    while (fgets(line, sizeof(line), fp)) {
        char *sep = strchr(line, '\t');
        char *end = strchr(line, '\n');
        require(sep && end && n < MAX_ROWS, "expected name, tab, integer, newline");
        *end = *sep = 0;
        require(valid_name(line) && (!n || strcmp(rows[n - 1].name, line) < 0),
                "bad name or sort order");
        rows[n].name = strdup(line);
        require(rows[n].name != NULL, "name allocation");
        rows[n++].value = decimal(sep + 1, MAX_ROWS);
    }
    require(n && !ferror(fp), "empty or unreadable source");
    fclose(fp);
    *count = n;
    return rows;
}
static inline void release_rows(Row *rows, size_t n) {
    for (size_t i = 0; i < n; ++i)
        free(rows[i].name);
    free(rows);
}
static inline void write_rows(FILE *fp, const Row *rows, uint32_t n) {
    for (uint32_t i = 0; i < n; ++i)
        fprintf(fp, "%s\t%u\n", rows[i].name, rows[i].value);
    require(!ferror(fp) && !fflush(fp), "write rows");
}
#endif

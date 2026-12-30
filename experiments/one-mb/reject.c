/* File-format regression tests. Each child has a fresh single-index API.
 * Recalculate the integrity check for structural errors so the parser
 * itself has to detect them. */
#include "search.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/wait.h>
#include <unistd.h>

static void digest(uint8_t *data, size_t n) {
    uint32_t hash = 2166136261u;
    for (size_t i = 0; i < n - 4; i++)
        hash = (hash ^ data[i]) * 16777619u;
    for (size_t i = 0; i < 4; i++)
        data[n - 4 + i] = (uint8_t)(hash >> (8 * i));
}
static int exercise(const uint8_t *data, size_t size, unsigned test) {
    if (allocate(0) || allocate(7800001))
        return 1;
    size_t n = test == 8 ? size / 2 : test == 9 ? 111 : size;
    uint8_t *p = allocate(n);
    if (!p || allocate(n))
        return 1;
    memcpy(p, data, n);
    switch (test) {
    case 0:
        break;
    case 1:
        p[n / 2] ^= 1;
        break;
    case 2:
        p[0] = 0;
        break;
    case 3:
        memset(p + 4, 0, 4);
        break;
    case 4:
        memset(p + 4, 255, 4);
        break;
    case 5:
        p[8] = 0;
        break;
    case 6:
        p[8] = 33;
        break;
    case 7:
        p[n - 5] = 1;
        break;
    case 8:
    case 9:
        memset(p + n - 12, 0, 8);
        break;
    case 10:
        p[9] = 255;
        p[10] = 255;
        break;
    case 11:
        memset(p + 9, 0, 30);
        break;
    case 12:
        memset(p + n / 2, 0, n / 2 - 12);
        break;
    case 13:
        memset(p + 4, 0, 4);
        p[4] = 1;
        break;
    default:
        return 1;
    }
    if (test > 1)
        digest(p, n);
    size_t result = open_index();
    if (test == 0)
        return result != 986818 || open_index() != result || origins() != 1000000;
    return result || directory_size() || origins() || open_index();
}
int main(int argc, char **argv) {
    if (argc != 2)
        return 2;
    FILE *fp = fopen(argv[1], "rb");
    if (!fp || fseek(fp, 0, SEEK_END))
        return 2;
    long size = ftell(fp);
    if (size < 1000 || size > 7800000)
        return 2;
    rewind(fp);
    uint8_t *raw = malloc(size);
    if (!raw || fread(raw, 1, size, fp) != (size_t)size || fclose(fp))
        return 2;
    for (unsigned i = 0; i < 14; i++) {
        pid_t pid = fork();
        if (pid < 0)
            return 2;
        if (pid == 0)
            _exit(exercise(raw, (size_t)size, i));
        int status = 0;
        if (waitpid(pid, &status, 0) != pid || !WIFEXITED(status) || WEXITSTATUS(status)) {
            fprintf(stderr, "Index open test %u failed\n", i);
            return 1;
        }
    }
    free(raw);
    puts("Valid file opened. All 13 damaged files rejected.");
    return 0;
}

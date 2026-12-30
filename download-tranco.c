// Build with cc -std=c17 -O2 download-tranco.c -o download-tranco
// Run with no arguments, or pass the path of a previously downloaded ZIP.
#define _POSIX_C_SOURCE 200809L
#include <errno.h>
#include <fcntl.h>
#include <limits.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/resource.h>
#include <sys/stat.h>
#include <sys/wait.h>
#include <unistd.h>

#define ZIP "top-1m.csv.zip"
#define CSV "top-1m.csv"
#define URL "https://tranco-list.eu/" ZIP
#define ROWS 1000000u

static int destination = -1;
static char stage[] = ".tranco-XXXXXX";

static void cleanup(void) {
    unlink(CSV);
    unlink(ZIP);
    unlinkat(destination, stage, AT_REMOVEDIR);
    close(destination);
}

static void fail(const char *message) {
    perror(message);
    exit(EXIT_FAILURE);
}

// Run a fixed tool without a shell, capturing only its standard output.
static void capture(char *const args[], const char *name, rlim_t max_size) {
    pid_t child = fork();
    if (child < 0) fail("fork");
    if (child == 0) {
        struct rlimit limit = {max_size, max_size};
        if (setrlimit(RLIMIT_FSIZE, &limit) || !freopen(name, "wbx", stdout)) {
            perror("Preparing output");
            _exit(1);
        }
        execv(args[0], args);
        perror(args[0]);
        _exit(1);
    }
    int status;
    while (waitpid(child, &status, 0) < 0)
        if (errno != EINTR) fail("waitpid");
    if (!WIFEXITED(status) || WEXITSTATUS(status) != 0) {
        fprintf(stderr, "%s failed. No files were installed.\n", args[0]);
        exit(EXIT_FAILURE);
    }
}

static void copy_zip(int fd) {
    struct stat info;
    if (fstat(fd, &info)) fail("Checking local ZIP");
    if (!S_ISREG(info.st_mode) || info.st_size > 25000000) {
        fprintf(stderr, "Expected a ZIP file up to 25 MB.\n");
        exit(EXIT_FAILURE);
    }
    FILE *source = fdopen(fd, "rb");
    FILE *output = fopen(ZIP, "wbx");
    if (!source || !output) fail("Opening ZIP");
    char buffer[65536];
    for (off_t left = info.st_size; left > 0; ) {
        size_t n = left > (off_t)sizeof buffer ? sizeof buffer : (size_t)left;
        if (fread(buffer, 1, n, source) != n || fwrite(buffer, 1, n, output) != n) {
            fprintf(stderr, "Could not copy the entire ZIP.\n");
            exit(EXIT_FAILURE);
        }
        left -= (off_t)n;
    }
    fclose(source);
    if (fclose(output)) fail("Saving ZIP");
}

static void check_csv(void) {
    FILE *file = fopen(CSV, "rb");
    if (!file) fail(CSV);
    char line[512], prefix[32];
    for (unsigned rank = 1; rank <= ROWS; ++rank) {
        int n = snprintf(prefix, sizeof prefix, "%u,", rank);
        if (!fgets(line, sizeof line, file) || strncmp(line, prefix, (size_t)n))
            goto invalid;
        size_t length = strcspn(line + n, ", \t\r\n");
        const char *tail = line + n + length;
        if (length && (!strcmp(tail, "\n") || !strcmp(tail, "\r\n") ||
                       (!*tail && feof(file)))) continue;
    invalid:
        fprintf(stderr, "Missing or invalid domain at rank %u.\n", rank);
        exit(EXIT_FAILURE);
    }
    if (fgetc(file) != EOF || ferror(file)) {
        fprintf(stderr, "Expected exactly 1,000,000 rows.\n");
        exit(EXIT_FAILURE);
    }
    fclose(file);
}

int main(int argc, char **argv) {
    if (argc > 2) {
        fprintf(stderr, "Usage: %s [downloaded.zip]\n", argv[0]);
        return EXIT_FAILURE;
    }
    int local = -1;
    if (argc == 2 && (local = open(argv[1], O_RDONLY | O_CLOEXEC)) < 0)
        fail(argv[1]);
    char path[PATH_MAX];
    ssize_t size = readlink("/proc/self/exe", path, sizeof path);
    if (size < 0) fail("Locating executable");
    if ((size_t)size >= sizeof path) return EXIT_FAILURE;
    path[size] = '\0';
    char *slash = strrchr(path, '/');
    if (!slash) return EXIT_FAILURE;
    slash[slash == path] = '\0';
    if (chdir(path)) fail(path);
    destination = open(".", O_DIRECTORY | O_RDONLY | O_CLOEXEC);
    if (destination < 0) fail(path);
    if (access(CSV, F_OK) == 0) {
        fprintf(stderr, "Keeping existing %s/%s unchanged.\n", path, CSV);
        return EXIT_FAILURE;
    }
    int existing = access(ZIP, F_OK) == 0;
    if (existing && local >= 0) {
        fprintf(stderr, "A ZIP is already present. Run without arguments to use it.\n");
        return EXIT_FAILURE;
    }
    if (existing && (local = open(ZIP, O_RDONLY | O_CLOEXEC | O_NOFOLLOW)) < 0)
        fail(ZIP);
    if (!mkdtemp(stage)) fail("Preparing temporary directory");
    if (chdir(stage)) {
        rmdir(stage);
        fail("Opening temporary directory");
    }
    atexit(cleanup);
    if (local >= 0) {
        copy_zip(local);
    } else {
        capture((char *[]){"/usr/bin/curl", "-q", "--fail", "--location",
                "--proto", "=https", "--connect-timeout", "15", "--max-time",
                "180", "--max-filesize", "25000000", "--output", "-", URL, NULL},
                ZIP, 25000000);
    }
    capture((char *[]){"/usr/bin/unzip", "-p", ZIP, CSV, NULL}, CSV, 64000000);
    check_csv();
    if (!existing && linkat(AT_FDCWD, ZIP, destination, ZIP, 0)) fail(ZIP);
    if (linkat(AT_FDCWD, CSV, destination, CSV, 0)) fail(CSV);
    printf("Verified 1,000,000 ranked domains. Saved %s and %s in %s\n", ZIP, CSV, path);
    return EXIT_SUCCESS;
}

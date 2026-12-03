#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/stat.h>
#include <sys/wait.h>
#include <unistd.h>

enum { length = 18664, page = 4096 };
static unsigned char contents[length];
#define CHECK(expr) do { if (!(expr)) { fprintf(stderr, "line %d: %s (errno %d)\n", __LINE__, #expr, errno); return 1; } } while (0)

static int fault(volatile unsigned char *addr, int store, int signal_number) {
    pid_t child = fork();
    if (child == 0) {
        if (store) *addr = 42;
        else (void)*addr;
        _exit(0);
    }
    int status;
    return child > 0 && waitpid(child, &status, 0) == child &&
        WIFSIGNALED(status) && WTERMSIG(status) == signal_number;
}

int main(int argc, char **argv) {
    CHECK(argc == 2 || argc == 3);
    int create = strcmp(argv[1], "--create") == 0;
    char path[] = "qt12-XXXXXX";
    int writer = create ? mkstemp(path) : -1;
    for (int index = 0; index < length; index++)
        contents[index] = (index * 31 + index / page) & 255;
    if (create) CHECK(writer >= 0 && write(writer, contents, length) == length);
    const char *source = create ? path : argv[1];
    int held = argc == 3 && strcmp(argv[2], "held") == 0;
    int next = argc == 3 && strcmp(argv[2], "next") == 0;
    if (next) {
        int input = open("/mnt/mapnext", O_RDONLY);
        CHECK(input >= 0);
        for (int offset = 0; offset < length; ) {
            ssize_t count = read(input, contents + offset, length - offset);
            CHECK(count > 0);
            offset += count;
        }
        CHECK(close(input) == 0);
    }
    int reader = open(source, O_RDONLY);
    CHECK(reader >= 0);
    if (reader != 4) {
        CHECK(writer != 4 && dup2(reader, 4) == 4);
        CHECK(close(reader) == 0);
    }
    if (held) CHECK(mmap(NULL, length, PROT_READ, MAP_SHARED, 4, 0) == MAP_FAILED && errno == ENOMEM);
    volatile unsigned char *first = mmap(NULL, length, PROT_READ, MAP_SHARED, 4, 0);
    CHECK(first != MAP_FAILED);
    CHECK(memcmp((const void *)first, contents, length) == 0);
    if (!create) {
        for (int index = length; index < 5 * page; ++index) CHECK(first[index] == 0);
        CHECK(mmap(NULL, length, PROT_READ | PROT_WRITE, MAP_SHARED, 4, 0) == MAP_FAILED && errno == EACCES);
        CHECK(mprotect((void *)first, page, PROT_READ | PROT_WRITE) == -1 && errno == EACCES);
    }
    CHECK(close(4) == 0);
    reader = open(source, O_RDONLY);
    CHECK(reader >= 0);
    volatile unsigned char *second = mmap(NULL, length-page, PROT_READ, MAP_SHARED, reader, page);
    CHECK(second != MAP_FAILED && close(reader) == 0);
    CHECK(memcmp((const void *)second, contents+page, length-page) == 0);
    if (!create) {
        CHECK(munmap((void *)(first + page), page) == 0);
        CHECK(first[2*page] == contents[2*page] && second[0] == contents[page]);
        if (held || next) {
            int marker = open(held ? "/tmp/old-ready" : "/tmp/new-ready", O_CREAT | O_EXCL | O_WRONLY, 0600);
            CHECK(marker >= 0 && close(marker) == 0);
            for (;;) {
                int named = open(source, O_RDONLY);
                if (named < 0) { CHECK(errno == ENOENT); break; }
                CHECK(close(named) == 0);
            }
            CHECK(memcmp((const void *)second, contents + page, length - page) == 0);
            CHECK(memcmp((const void *)first, contents, page) == 0);
            if (next) return 0;
            execl("/bin/hello-linux", "hello-linux", (char *)NULL);
            return 3;
        }
        if (argc == 3 && strcmp(argv[2], "store") == 0) {
            *first = 42;
            return 2;
        }
        if (argc == 3 && strcmp(argv[2], "exec") == 0) {
            execl("/bin/hello-linux", "hello-linux", (char *)NULL);
            return 3;
        }
        if (argc == 3 && strcmp(argv[2], "exit") == 0) return 0;
    }
    if (create) {
        char moved[sizeof(path)+8];
        snprintf(moved, sizeof(moved), "%s-moved", path);
        CHECK(rename(path, moved) == 0 && unlink(moved) == 0);
        CHECK(pwrite(writer, "A", 1, page) == 1);
        CHECK(first[page] == 'A' && second[0] == 'A');
        CHECK(mprotect((void *)first, page, PROT_READ|PROT_WRITE) == -1 && errno == EACCES);
        CHECK(fault(first, 1, SIGSEGV));
        CHECK(ftruncate(writer, page+1) == 0 && close(writer) == 0);
        CHECK(first[page] == 'A' && first[page+1] == 0 && second[1] == 0);
        CHECK(fault(first+2*page, 0, SIGBUS) && fault(second+page, 0, SIGBUS));
    }
    CHECK(munmap((void *)second, length-page) == 0 && munmap((void *)first, length) == 0);
    puts("shared-file-map PASS");
    return 0;
}

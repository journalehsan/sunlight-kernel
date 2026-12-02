#define _GNU_SOURCE
#include <fcntl.h>
#include <stdio.h>
#include <string.h>
#include <sys/mman.h>
#include <unistd.h>

enum { page = 4096, span = 191827968, file_size = 190973792 };
#define CHECK(test) do { if (!(test)) { perror(#test); return 1; } } while (0)

static unsigned char pattern(size_t offset)
{
    return (offset / page + offset % page * 7 + 1) % 251;
}

int main(void)
{
    int fd = open("/mnt/dsodata", O_RDONLY);
    CHECK(fd >= 0);
    unsigned char *base = mmap(NULL, span, PROT_READ, MAP_PRIVATE, fd, 0);
    CHECK(base != MAP_FAILED);
    for (size_t off = 0; off < file_size; off += page)
        CHECK(base[off] == pattern(off));
    CHECK(base[file_size - 1] == pattern(file_size - 1) && base[file_size] == 0);
    const size_t start[] = {0x577000, 0x6e91000, 0xb3fa000};
    const size_t offset[] = {0x577000, 0x6e91000, 0xb3f9000};
    const size_t end[] = {0x6e91000, 0xb3fa000, span};
    const int prot[] = {PROT_READ | PROT_EXEC, PROT_READ, PROT_READ | PROT_WRITE};
    for (int seg = 0; seg < 3; ++seg) {
        unsigned char left = base[start[seg] - 1];
        CHECK(mmap(base + start[seg], end[seg] - start[seg], prot[seg],
                   MAP_PRIVATE | MAP_FIXED, fd, offset[seg]) == base + start[seg]);
        CHECK(base[start[seg] - 1] == left);
        for (size_t pos = start[seg]; pos < end[seg]; pos += page) {
            size_t off = offset[seg] + pos - start[seg];
            if (off < file_size) CHECK(base[pos] == pattern(off));
        }
    }
    base[0xb3fa000] ^= 255;
    unsigned char original;
    CHECK(pread(fd, &original, 1, 0xb3f9000) == 1);
    CHECK(original == pattern(0xb3f9000) && original != base[0xb3fa000]);
    memset(base + 0xb620ee0, 0, 0x120);
    CHECK(mmap(base + 0xb621000, span - 0xb621000, PROT_READ | PROT_WRITE,
               MAP_PRIVATE | MAP_FIXED | MAP_ANONYMOUS, -1, 0) == base + 0xb621000);
    for (size_t pos = 0xb621000; pos < span; pos += page) CHECK(base[pos] == 0);
    CHECK(mprotect(base + 0xb3fa000, 0x21d000, PROT_READ) == 0);
    CHECK(close(fd) == 0 && munmap(base, span) == 0);
    puts("large DSO mapping passed");
    return 0;
}

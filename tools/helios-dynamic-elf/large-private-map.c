#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <stdint.h>
#include <stdio.h>
#include <sys/mman.h>
#include <unistd.h>

enum { page = 4096, boundary = 16 << 20, extent = 45821952, file_size = 43945840 };
static const char path[] = "/mnt/mapdata";

static unsigned char pattern(size_t offset)
{
    return (offset / page + offset % page * 7 + 1) % 251;
}

#define CHECK(expr) do { if (!(expr)) { printf("mapcheck line %d errno %d\n", __LINE__, errno); return 1; } } while (0)

int main(void)
{
    const size_t sizes[] = {boundary - page, boundary, boundary + page, extent};
    for (size_t index = 0; index < sizeof sizes / sizeof *sizes; ++index) {
        size_t length = sizes[index];
        int fd = open(path, O_RDONLY);
        CHECK(fd >= 0);
        unsigned char *base = mmap(NULL, length, PROT_READ, MAP_PRIVATE, fd, 0);
        CHECK(base != MAP_FAILED);
        for (size_t offset = 0; offset < length && offset < file_size; offset += page) {
            CHECK(base[offset] == pattern(offset));
            if (offset + page <= file_size)
                CHECK(base[offset + page - 1] == pattern(offset + page - 1));
        }
        if (length == extent) {
            CHECK(base[file_size - 1] == pattern(file_size - 1));
            CHECK(base[file_size] == 0);
            const size_t offsets[] = {0x18000, 0x1873000, 0x28e0000};
            const size_t ends[] = {0x1873000, 0x28e0000, extent};
            const int protections[] = {PROT_READ | PROT_EXEC, PROT_READ, PROT_READ | PROT_WRITE};
            for (size_t seg = 0; seg < 3; ++seg) {
                size_t offset = offsets[seg];
                CHECK(mmap(base + offset, ends[seg] - offset, protections[seg],
                           MAP_FIXED | MAP_PRIVATE, fd, offset) == base + offset);
                CHECK(base[offset] == pattern(offset));
            }
        }
        CHECK(mprotect(base + page, page, PROT_READ | PROT_WRITE) == 0);
        base[page] ^= 255;
        unsigned char original;
        CHECK(pread(fd, &original, 1, page) == 1 && original == pattern(page));
        CHECK(close(fd) == 0);
        CHECK(base[page] == (unsigned char)(original ^ 255));
        CHECK(mprotect(base + page, page, PROT_READ) == 0);
        CHECK(munmap(base, length) == 0);
        printf("mapcheck passed %zu\n", length);
    }
    return 0;
}

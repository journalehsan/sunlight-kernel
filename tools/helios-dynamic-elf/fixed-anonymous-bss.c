#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <string.h>
#include <sys/mman.h>
#include <unistd.h>

enum { PAGE = 4096 };

static int check(int fd, size_t pages)
{
    size_t span = pages * PAGE;
    unsigned char *base = mmap(NULL, span + 2 * PAGE, PROT_READ,
                               MAP_PRIVATE, fd, 0);
    if (base == MAP_FAILED)
        return 1;
    unsigned char first[PAGE], last[PAGE];
    memcpy(first, base, PAGE);
    memcpy(last, base + PAGE + span, PAGE);
    unsigned char *middle = base + PAGE;
    unsigned char *result = mmap(middle, span, PROT_READ | PROT_WRITE,
                                 MAP_PRIVATE | MAP_FIXED | MAP_ANONYMOUS, -1, 0);
    if (pages == 1025) {
        if (result != MAP_FAILED || errno != ENOMEM)
            return 2;
        unsigned char expected[PAGE];
        for (size_t index = 0; index < pages + 2; ++index) {
            if (pread(fd, expected, PAGE, index * PAGE) != PAGE ||
                memcmp(base + index * PAGE, expected, PAGE))
                return 3;
        }
    } else {
        for (int round = 0; round < 2; ++round) {
            if (result != middle)
                return 4;
            for (size_t index = 0; index < span; ++index)
                if (middle[index])
                    return 5;
            memset(middle, 0xa5, span);
            if (round == 0)
                result = mmap(middle, span, PROT_READ | PROT_WRITE,
                              MAP_PRIVATE | MAP_FIXED | MAP_ANONYMOUS, -1, 0);
        }
        if (mprotect(middle, span, PROT_READ) || middle[span - 1] != 0xa5)
            return 6;
    }
    if (memcmp(base, first, PAGE) || memcmp(middle + span, last, PAGE))
        return 7;
    if (pages != 458 && munmap(base, span + 2 * PAGE))
        return 8;
    return 0;
}

#ifdef TEST_ROLLBACK
static int check_rollback(int fd, int mode)
{
    unsigned char *base = (void *)0x20001ff000UL;
    if (mmap(base, PAGE, PROT_READ, MAP_PRIVATE | MAP_FIXED, fd, 0) != base)
        return 11;
    unsigned char expected[PAGE];
    memcpy(expected, base, PAGE);
    size_t span = (459 + mode) * PAGE;
    if (mmap(base, span, PROT_READ | PROT_WRITE,
             MAP_PRIVATE | MAP_FIXED | MAP_ANONYMOUS, -1, 0) != MAP_FAILED ||
        errno != ENOMEM || memcmp(base, expected, PAGE))
        return 12;
    if (mmap(base + PAGE, PAGE, PROT_READ | PROT_WRITE,
             MAP_FIXED_NOREPLACE | MAP_PRIVATE | MAP_ANONYMOUS, -1, 0) != base + PAGE)
        return 13;
    if (munmap(base, 2 * PAGE))
        return 14;
    printf("fixed-anon rollback mode=%d preserves file and hole\n", mode);
    return 0;
}
#endif

int main(void)
{
    int fd = open("/mnt/mapdata", O_RDONLY);
    if (fd < 0)
        return 10;
#ifdef TEST_ROLLBACK
    for (int mode = 0; mode < 2; ++mode) {
        int status = check_rollback(fd, mode);
        if (status)
            return status;
    }
#endif
    const size_t cases[] = {31, 32, 33, 1024, 1025, 458};
    for (size_t index = 0; index < sizeof cases / sizeof cases[0]; ++index) {
        int status = check(fd, cases[index]);
        printf("fixed-anon pages=%zu status=%d\n", cases[index], status);
        if (status)
            return status;
    }
    return close(fd) != 0;
}

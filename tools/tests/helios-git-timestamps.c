static long call(long number, long first, long second, long third)
{
    __asm__ volatile("syscall" : "+a"(number) : "D"(first), "S"(second), "d"(third)
                     : "rcx", "r11", "memory");
    return number;
}

#ifdef NATIVE
#define STAT 190
#define FSTAT 191
#define OPEN 40
#define WRITE 43
#define EXIT 20
#else
#define STAT 4
#define FSTAT 5
#define OPEN 2
#define WRITE 1
#define EXIT 60
#endif

static unsigned long long nano(const unsigned long long *record, int change)
{
#ifdef NATIVE
    return record[3 + change];
#else
    int index = 11 + 2 * change;
    return record[index] * 1000000000ULL + record[index + 1];
#endif
}

#ifndef RAPID
static void hexadecimal(char *line, unsigned long long value)
{
    for (int index = 15; index >= 0; --index) {
        line[index] = "0123456789abcdef"[value & 15];
        value >>= 4;
    }
}
#endif

void _start(void)
{
    const char *path = "/tmp/ghistory/sample";
    unsigned long long path_stat[18], fd_stat[18];
#ifdef RAPID
    long fd = call(OPEN, (long)path, 2, 0);
    if (fd < 0)
        call(EXIT, 1, 0, 0);
    int shared_tick = 0, later_tick = 0;
    for (int attempt = 0; attempt < 200 && !(shared_tick && later_tick); ++attempt) {
        for (int pass = 0; pass < 2; ++pass) {
            if (call(44, fd, 0, 0) != 0 ||
                call(WRITE, fd, (long)(pass ? "S" : "X"), 1) != 1 ||
                call(FSTAT, fd, (long)(pass ? fd_stat : path_stat), 0) != 0)
                call(EXIT, 2, 0, 0);
        }
        unsigned long long first = nano(path_stat, 0);
        unsigned long long second = nano(fd_stat, 0);
        if (!first || second < first || first % 10000000 || second % 10000000 ||
            nano(path_stat, 1) != first || nano(fd_stat, 1) != second)
            call(EXIT, 3, 0, 0);
        shared_tick |= first == second;
        later_tick |= first < second;
    }
    if (!(shared_tick && later_tick))
        call(EXIT, 4, 0, 0);
    const char evidence[] = "same tick and later tick observed\n";
    if (call(WRITE, 1, (long)evidence, sizeof(evidence) - 1) != sizeof(evidence) - 1)
        call(EXIT, 5, 0, 0);
    call(EXIT, 0, 0, 0);
#else
    long fd = call(OPEN, (long)path, 0, 0);
    if (fd < 0 || call(STAT, (long)path, (long)path_stat, 0) != 0 ||
        call(FSTAT, fd, (long)fd_stat, 0) != 0)
        call(EXIT, 1, 0, 0);
    unsigned long long modified = nano(path_stat, 0);
    unsigned long long changed = nano(path_stat, 1);
    if (!modified || !changed || modified != nano(fd_stat, 0) || changed != nano(fd_stat, 1))
        call(EXIT, 2, 0, 0);
    char line[34];
    hexadecimal(line, modified);
    line[16] = ' ';
    hexadecimal(line + 17, changed);
    line[33] = '\n';
    if (call(WRITE, 1, (long)line, sizeof(line)) != sizeof(line))
        call(EXIT, 3, 0, 0);
    call(EXIT, 0, 0, 0);
#endif
}

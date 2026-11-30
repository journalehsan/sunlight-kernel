static long call(long number, long first, long second, long third)
{
    __asm__ volatile("syscall" : "+a"(number) : "D"(first), "S"(second), "d"(third)
                     : "rcx", "r11", "memory");
    return number;
}

#define CALL(number, first, second, third) call(number, (long)(first), (long)(second), (long)(third))
typedef unsigned long Word;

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

static void hex(Word value)
{
    char digits[18];
    unsigned index = sizeof(digits) - 1;
    int negative = (long)value < 0;
    if (negative)
        value = 0 - value;
    digits[index] = ' ';
    do {
        --index;
        digits[index] = "0123456789abcdef"[value & 15];
        value >>= 4;
    } while (value);
    if (negative)
        digits[--index] = '-';
    CALL(WRITE, 1, digits + index, sizeof(digits) - index);
}

static void stat_record(const Word *stat)
{
#ifdef NATIVE
    hex(stat[0]);
    hex(stat[2] & 0xffff);
    hex(stat[3]);
    hex(stat[4]);
#else
    hex(stat[6]);
    hex(stat[3] & 0xffffffff);
    hex(stat[11] * 1000000000UL + stat[12]);
    hex(stat[13] * 1000000000UL + stat[14]);
    hex(stat[1]);
#endif
}

#ifdef EDIT
static Word realtime(void)
{
    Word time[2];
    if (CALL(228, 0, time, 0))
        CALL(EXIT, 3, 0, 0);
    return time[0] * 1000000000UL + time[1];
}

static void wait_bucket(Word target)
{
    const Word delay[2] = {0, 100000000};
    for (unsigned retry = 0; retry < 500000; ++retry) {
        if (realtime() >= target)
            return;
        if (retry % 1024 == 0 && CALL(35, delay, 0, 0))
            CALL(EXIT, 4, 0, 0);
    }
    CALL(EXIT, 5, 0, 0);
}

static Word edit(long fd, const char *bytes)
{
    if (CALL(8, fd, 0, 0) || CALL(WRITE, fd, bytes, 14) != 14)
        CALL(EXIT, 6, 0, 0);
    return realtime();
}

void _start(void)
{
    const char *path = "/mnt/fatbase";
    Word record[18], samples[3];
    long fd = CALL(OPEN, path, 02, 0);
    if (fd < 0)
        CALL(EXIT, 7, 0, 0);
    const Word bucket = 2000000000UL;
    Word start = realtime();
    Word boundary = start - start % bucket + bucket;
    wait_bucket(boundary);
    samples[0] = edit(fd, "edit1 version\n");
    if (CALL(FSTAT, fd, record, 0))
        CALL(EXIT, 8, 0, 0);
    stat_record(record);
    samples[1] = edit(fd, "edit2 version\n");
    if (CALL(FSTAT, fd, record, 0))
        CALL(EXIT, 9, 0, 0);
    stat_record(record);
    wait_bucket(boundary + bucket);
    samples[2] = edit(fd, "edit3 version\n");
    if (CALL(FSTAT, fd, record, 0))
        CALL(EXIT, 10, 0, 0);
    stat_record(record);
    for (unsigned index = 0; index < 3; ++index)
        hex(samples[index]);
    CALL(WRITE, 1, "\n", 1);
    CALL(EXIT, 0, 0, 0);
}
#else
void _start(void)
{
    const char *path = "/mnt/fatbase";
    Word by_path[18], by_fd[18], later[18];
    long fd = CALL(OPEN, path, 0, 0);
    if (fd < 0 || CALL(STAT, path, by_path, 0) || CALL(FSTAT, fd, by_fd, 0) ||
        CALL(STAT, "/mnt/fatlater", later, 0))
        CALL(EXIT, 1, 0, 0);
    stat_record(by_path);
    stat_record(by_fd);
    stat_record(later);
    if (CALL(STAT, "/mnt", later, 0))
        CALL(EXIT, 2, 0, 0);
    stat_record(later);
#ifdef NATIVE
    hex(CALL(153, fd, 0, 0));
    hex(CALL(154, "/mnt", 0, 0));
#else
    hex(CALL(83, "/mnt/git-repo", 0777, 0));
    hex(CALL(OPEN, "/mnt/check.lock", 0301, 0600));
    hex(CALL(OPEN, path, 02, 0));
    hex(CALL(OPEN, path, 01002, 0));
    hex(CALL(90, path, 0600, 0));
    hex(CALL(82, path, "/mnt/renamed", 0));
    hex(CALL(87, path, 0, 0));
    hex(CALL(74, fd, 0, 0));
    hex(CALL(75, fd, 0, 0));
    hex(CALL(306, fd, 0, 0));
#endif
    CALL(WRITE, 1, "\n", 1);
    CALL(EXIT, 0, 0, 0);
}
#endif

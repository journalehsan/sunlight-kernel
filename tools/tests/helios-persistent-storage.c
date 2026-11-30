static long call(long number, long first, long second, long third)
{
    __asm__ volatile("syscall" : "+a"(number) : "D"(first), "S"(second), "d"(third)
                     : "rcx", "r11", "memory");
    return number;
}

#define CALL(number, first, second, third) call(number, (long)(first), (long)(second), (long)(third))
#define CHECK(condition, status) do { if (!(condition)) CALL(EXIT, status, 0, 0); } while (0)
#define BUCKET 2000000000UL

#ifdef NATIVE
#ifdef PRIVATE_DATA
#define DIR "/mnt/work/n10"
#else
#define DIR "/state/users/0/n8"
#endif
#define OPEN 40
#define READ 42
#define CLOSE 41
#define WRITE 43
#define STAT 190
#define FSTAT 191
#define MKDIR 62
#define RENAME 66
#define UNLINK 65
#define SYNC 153
#define CLOCK 88
#define YIELD 21
#define EXIT 20
#define MTIME(record) (record[3])
#define MODE(record) (record[2] & 07777)
#define CHMOD 67
#else
#ifdef PRIVATE_DATA
#define DIR "/mnt/work/h10"
#else
#define DIR "/state/users/0/h8"
#endif
#define OPEN 2
#define READ 0
#define CLOSE 3
#define WRITE 1
#define STAT 4
#define FSTAT 5
#define MKDIR 83
#define RENAME 82
#define UNLINK 87
#define SYNC 74
#define CLOCK 228
#define YIELD 24
#define EXIT 60
#define MTIME(record) (record[11] * 1000000000UL + record[12])
#define MODE(record) (record[3] & 07777)
#define CHMOD 90
#endif

typedef unsigned long Word;

static Word now(void)
{
    Word time[2];
    CHECK(CALL(CLOCK, 0, time, 0) == 0, 10);
    return time[0] * 1000000000UL + time[1];
}

static Word mtime(const char *path)
{
    Word stat[18];
    CHECK(CALL(STAT, path, stat, 0) == 0, 11);
    return MTIME(stat);
}

static void next_bucket(Word time)
{
    for (unsigned retry = 0; retry < 4000000; ++retry) {
        if (now() / BUCKET > time / BUCKET)
            return;
        if (retry % 128 == 0)
            CHECK(CALL(YIELD, 0, 0, 0) == 0, 12);
    }
    CHECK(0, 13);
}

void _start(void)
{
    const char *lock = DIR "/a.lock", *file = DIR "/final";
    CHECK(CALL(MKDIR, DIR, 0700, 0) == 0, 20);
#ifdef PRIVATE_DATA
    Word mode_record[18];
    CHECK(CALL(STAT, DIR, mode_record, 0) == 0 && MODE(mode_record) == 0700, 42);
    CHECK(CALL(CHMOD, DIR, 0700, 0) == 0, 43);
    const char *readonly = "/mnt/work/readonly";
    CHECK(CALL(STAT, readonly, mode_record, 0) == 0 && MODE(mode_record) == 0400, 51);
    CHECK(CALL(CHMOD, readonly, 0400, 0) == 0, 52);
#ifdef NATIVE
    CHECK(CALL(OPEN, readonly, 2, 0) < 0, 53);
#else
    CHECK(CALL(OPEN, readonly, 2, 0) == -30, 53);
#endif
#endif
    Word dir_before = mtime(DIR);
    CHECK(dir_before && dir_before % BUCKET == 0, 21);
    next_bucket(dir_before);
    long fd = CALL(OPEN, lock, 0101 | 0200, 0600);
    CHECK(fd >= 0, 22);
#ifdef PRIVATE_DATA
    CHECK(CALL(FSTAT, fd, mode_record, 0) == 0 && MODE(mode_record) == 0600, 44);
    CHECK(CALL(CHMOD, lock, 0600, 0) == 0, 45);
#ifdef NATIVE
    CHECK(CALL(CHMOD, lock, 0700, 0) < 0, 46);
    CHECK(CALL(168, 1, 3, "/mnt/work") == -1, 47);
#else
    CHECK(CALL(CHMOD, lock, 0700, 0) == -95, 46);
#endif
#endif
    CHECK(CALL(OPEN, lock, 0101 | 0200, 0600) < 0, 23);
    CHECK(mtime(DIR) > dir_before, 24);
    CHECK(CALL(WRITE, fd, "new\n", 4) == 4, 25);
    CHECK(CALL(SYNC, fd, 0, 0) == 0, 26);
#ifndef NATIVE
    CHECK(CALL(75, fd, 0, 0) == 0, 27);
    CHECK(CALL(74, -1, 0, 0) == -9 && CALL(75, -1, 0, 0) == -9, 28);
#endif
    Word record[18];
    CHECK(CALL(FSTAT, fd, record, 0) == 0, 29);
    Word before = mtime(lock);
    CHECK(before == MTIME(record), 30);
    CHECK(CALL(CLOSE, fd, 0, 0) == 0, 31);
    next_bucket(before);
    fd = CALL(OPEN, lock, 01001, 0600);
    CHECK(fd >= 0, 32);
    Word truncated = mtime(lock);
    CHECK(truncated > before, 33);
    next_bucket(truncated);
    CHECK(CALL(WRITE, fd, "new\n", 4) == 4, 34);
    Word written = mtime(lock);
    CHECK(written > truncated, 35);
    CHECK(CALL(SYNC, fd, 0, 0) == 0 && CALL(CLOSE, fd, 0, 0) == 0, 36);
    CHECK(CALL(RENAME, lock, file, 0) == 0, 37);
    CHECK(mtime(file) == written && mtime(DIR) >= written, 38);
    fd = CALL(OPEN, lock, 0101 | 0200, 0600);
    CHECK(fd >= 0 && CALL(CLOSE, fd, 0, 0) == 0, 39);
    next_bucket(mtime(DIR));
    CHECK(CALL(UNLINK, lock, 0, 0) == 0 && mtime(DIR) > written, 40);
#ifdef PRIVATE_DATA
    fd = CALL(OPEN, file, 0, 0);
    char content[4];
    CHECK(fd >= 0 && CALL(READ, fd, content, sizeof(content)) == sizeof(content), 48);
    CHECK(content[0] == 'n' && content[1] == 'e' && content[2] == 'w' && content[3] == '\n', 49);
    CHECK(CALL(CLOSE, fd, 0, 0) == 0, 50);
#endif
    CHECK(CALL(WRITE, 1, "storage PASS\n", 13) == 13, 41);
    CALL(EXIT, 0, 0, 0);
}

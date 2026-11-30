static long call(long number, long first, long second, long third, long fourth)
{
    register long arg4 __asm__("r10") = fourth;
    __asm__ volatile("syscall" : "+a"(number)
                     : "D"(first), "S"(second), "d"(third), "r"(arg4)
                     : "rcx", "r11", "memory");
    return number;
}

#ifdef HELIOS
#define READ 0
#define WRITE 1
#define CLOSE 3
#define EXIT 60
#define MMAP 9
#define MUNMAP 11
#define MAP_CHECK 41
#else
#define READ 42
#define WRITE 43
#define CLOSE 41
#define EXIT 20
#define MMAP 50
#define MUNMAP 51
#define MAP_CHECK 16
#endif

#define PTR(value) ((long)(value))
#define CHECK(condition, status) do { if (!(condition)) finish(status); } while (0)
#define SHARED "/root/Downloads/c2k3a"

static __attribute__((noreturn)) void finish(long status)
{
    call(EXIT, status, 0, 0, 0);
    __builtin_trap();
}

static long open_file(long directory, const char *path, long flags)
{
#ifdef HELIOS
    return call(257, directory, PTR(path), flags, 0644);
#else
    (void)directory;
    return call(40, PTR(path), flags, 0644, 0);
#endif
}

static void put(long directory, const char *path, const char *data, long length, int status)
{
    long fd = open_file(directory, path, 0101 | 01000);
    CHECK(fd >= 0, status);
    CHECK(call(WRITE, fd, PTR(data), length, 0) == length, status + 1);
    CHECK(call(CLOSE, fd, 0, 0, 0) == 0, status + 2);
}

static long map_private(long fd)
{
    long number = MMAP;
    register long flags __asm__("r10") = 2;
    register long file __asm__("r8") = fd;
    register long offset __asm__("r9") = 0;
    __asm__ volatile("syscall" : "+a"(number)
                     : "D"(0L), "S"(4096L), "d"(3L), "r"(flags), "r"(file), "r"(offset)
                     : "rcx", "r11", "memory");
    return number;
}

static void expect(long directory, const char *path, const char *data, long length, int status)
{
    char buffer[16];
    long fd = open_file(directory, path, 0);
    CHECK(fd >= 0, status);
    volatile char *mapped = 0;
#if defined(HELIOS) && !defined(ORDINARY)
    if (status == MAP_CHECK) {
        char entries[128];
        CHECK(call(217, -1, PTR(entries), sizeof(entries), 0) == -9, 119);
        CHECK(call(217, fd, PTR(entries), sizeof(entries), 0) == -20, 120);
        long proc = open_file(-100, "/proc", 0200000);
        CHECK(proc >= 0, 121);
        CHECK(call(217, proc, PTR(entries), sizeof(entries), 0) > 0, 122);
        CHECK(call(CLOSE, proc, 0, 0, 0) == 0, 123);
    }
#endif
    if (status == MAP_CHECK) {
        long address = map_private(fd);
        CHECK(address > 0, 80);
        mapped = (volatile char *)address;
        for (long index = 0; index < length; ++index)
            CHECK(mapped[index] == data[index], 81);
        CHECK(mapped[length] == 0, 82);
        mapped[0] = 'X';
    }
    CHECK(call(READ, fd, PTR(buffer), sizeof(buffer), 0) == length, status + 1);
    for (long index = 0; index < length; ++index)
        CHECK(buffer[index] == data[index], status + 2);
    CHECK(call(CLOSE, fd, 0, 0, 0) == 0, status + 3);
    if (mapped) {
        CHECK(mapped[0] == 'X', 83);
        CHECK(call(MUNMAP, PTR(mapped), 4096, 0, 0) == 0, 84);
    }
}

#ifdef HELIOS
#ifdef ORDINARY
static void print_capacity(const char *path, long length, const unsigned long *stat)
{
    call(WRITE, 1, PTR(path), length, 0);
    const unsigned int fields[] = {9, 2, 3, 4};
    for (unsigned int index = 0; index < sizeof(fields) / sizeof(fields[0]); ++index) {
        char digits[22];
        unsigned int start = sizeof(digits);
        unsigned long value = stat[fields[index]];
        do {
            digits[--start] = '0' + value % 10;
            value /= 10;
        } while (value);
        digits[--start] = ' ';
        call(WRITE, 1, PTR(digits + start), sizeof(digits) - start, 0);
    }
    call(WRITE, 1, PTR("\n"), 1, 0);
}
#endif

static void expect_mounts(void)
{
    unsigned long stat[15];
    CHECK(call(137, PTR("/"), PTR(stat), 0, 0) == 0, 90);
    CHECK(stat[0] == 0x01021994 && stat[1] > 0 && stat[2] > 0
          && stat[3] <= stat[2] && stat[4] == stat[3], 91);
#ifdef ORDINARY
    print_capacity("/", 1, stat);
    CHECK(call(137, PTR("/mnt"), PTR(stat), 0, 0) == 0, 85);
    CHECK(stat[0] == 0x4d44 && stat[2] > 0 && stat[3] <= stat[2], 93);
    print_capacity("/mnt", 4, stat);
    CHECK(call(137, PTR("/state"), PTR(stat), 0, 0) == 0, 94);
    print_capacity("/state", 6, stat);
#else
    CHECK(call(137, PTR("/boot/absent-c2k4b"), PTR(stat), 0, 0) == -2, 92);
    CHECK(call(137, PTR("/boot"), PTR(stat), 0, 0) == 0, 85);
#endif
    CHECK(stat[0] == 0x4d44 && stat[2] > 0 && stat[3] <= stat[2], 86);
    long fd = open_file(-100, "/proc/self/mountinfo", 0);
    CHECK(fd >= 0, 87);
    char buffer[1024];
    long length = call(READ, fd, PTR(buffer), sizeof(buffer), 0);
    CHECK(length > 0, 88);
#ifdef ORDINARY
    call(WRITE, 1, PTR(buffer), length, 0);
    const char *targets[] = {" /mnt ", " /state "};
#else
    const char *targets[] = {" /boot "};
#endif
    for (unsigned int target = 0; target < sizeof(targets) / sizeof(targets[0]); ++target) {
        int found = 0;
        for (long i = 0; i < length; ++i) {
            long j = 0;
            while (targets[target][j] && i + j < length && buffer[i + j] == targets[target][j])
                ++j;
            if (!targets[target][j])
                found = 1;
        }
        CHECK(found, 89);
    }
    CHECK(call(CLOSE, fd, 0, 0, 0) == 0, 95);
}
#endif

#if defined(ORDINARY) && defined(HELIOS)
static void expect_directory(const char *path, const char *expected, unsigned char type)
{
    unsigned char bytes[512];
    long fd = open_file(-100, path, 0200000);
    CHECK(fd >= 0, 124);
    CHECK(call(217, fd, PTR(bytes), 1, 0) == -22, 125);
    long duplicate = call(32, fd, 0, 0, 0);
    CHECK(duplicate >= 0, 126);
    unsigned long position = 0;
    int found = 0;
    for (;;) {
        long size = call(217, (position & 1) ? fd : duplicate, PTR(bytes), sizeof(bytes), 0);
        CHECK(size >= 0 && size <= (long)sizeof(bytes), 127);
        if (!size)
            break;
        for (long offset = 0; offset < size;) {
            const unsigned char *row = bytes + offset;
            CHECK(size - offset >= 24, 128);
            unsigned int length = row[16] | ((unsigned int)row[17] << 8);
            CHECK(length >= 24 && !(length & 7) && length <= size - offset, 129);
            unsigned long next = 0;
            for (unsigned int index = 0; index < 8; ++index)
                next |= (unsigned long)row[8 + index] << (8 * index);
            CHECK(next == ++position, 130);
            const char *name = (const char *)(row + 19);
            unsigned int index = 0;
            while (19 + index < length && expected[index] && expected[index] == name[index])
                ++index;
            if (19 + index < length && !expected[index] && !name[index]) {
                CHECK(!found && row[18] == type, 131);
                found = 1;
            }
            offset += length;
        }
    }
    CHECK(found && call(217, fd, PTR(bytes), sizeof(bytes), 0) == 0, 132);
    CHECK(call(CLOSE, duplicate, 0, 0, 0) == 0, 133);
    CHECK(call(CLOSE, fd, 0, 0, 0) == 0, 134);
    CHECK(call(217, fd, PTR(bytes), sizeof(bytes), 0) == -9, 135);
    fd = open_file(-100, "/mnt/GO.TXT", 0);
    CHECK(fd >= 0 && call(217, fd, PTR(bytes), sizeof(bytes), 0) == -20, 136);
    CHECK(call(CLOSE, fd, 0, 0, 0) == 0, 137);
}
#endif

__attribute__((used, noreturn)) void workload(long *stack)
{
#if defined(ORDINARY) && defined(HELIOS)
    if (stack[0] == 2 && *(const char *)stack[2] == 'o') {
        expect_mounts();
        finish(0);
    }
    expect_directory("/root", ".config", 4);
    expect_directory("/mnt", "GO.TXT", 8);
    expect(-100, "SHARED.TXT", "native+n", 8, MAP_CHECK);
    put(-100, "SHARED.TXT", "native+n+h", 10, 45);
    char command;
    CHECK(call(READ, 0, PTR(&command), 1, 0) == 1 && command == 'G', 52);
    CHECK(call(WRITE, 1, PTR("R"), 1, 0) == 1, 51);
#elif defined(ORDINARY)
    CHECK(stack[0] == 2, 10);
    const char *phase = (const char *)stack[2];
    if (*phase == 'c') {
        put(-100, "SHARED.TXT", "native", 6, 12);
        long fd = open_file(-100, "SHARED.TXT", 02001);
        CHECK(fd >= 0, 70);
        CHECK(call(44, fd, 0, 0, 0) == 0, 71);
        CHECK(call(WRITE, fd, PTR("+n"), 2, 0) == 2, 72);
        CHECK(call(153, fd, 0, 0, 0) == 0, 73);
        CHECK(call(CLOSE, fd, 0, 0, 0) == 0, 74);
        expect(-100, "SHARED.TXT", "native+n", 8, MAP_CHECK);
        CHECK(call(WRITE, 1, PTR("native create PASS\n"), 19, 0) == 19, 75);
    } else {
        CHECK(*phase == 'v', 15);
        expect(-100, "SHARED.TXT", "native+n+h", 10, MAP_CHECK);
        expect(-100, "RESULT.TXT", "R", 1, 20);
        CHECK(call(WRITE, 1, PTR("shared workload PASS\n"), 21, 0) == 21, 76);
    }
#elif defined(HELIOS)
    (void)stack;
    expect_mounts();
    char command;
    unsigned char stat[144];
    long dir = open_file(-100, SHARED, 0200000);
    CHECK(dir >= 0, 40);
    CHECK(call(258, dir, PTR("scratch"), 0700, 0) == 0, 100);
    CHECK(call(262, dir, PTR("scratch"), PTR(stat), 0) == 0, 101);
    CHECK((stat[25] & 0xf0) == 0x40, 102);
    CHECK(call(262, -100, PTR("original"), PTR(stat), 0) == 0, 103);
    CHECK(stat[48] == 6, 104);
    expect(-100, "original", "native", 6, 41);
    CHECK(call(264, dir, PTR("original"), dir, PTR("scratch-file")) == 0, 105);
    CHECK(call(263, dir, PTR("scratch-file"), 0, 0) == 0, 106);
    CHECK(call(262, dir, PTR("scratch-file"), PTR(stat), 0) == -2, 107);
    put(dir, "original", "helios", 6, 45);
    put(-100, "second", "second", 6, 48);
    CHECK(call(WRITE, 1, PTR("R"), 1, 0) == 1, 51);
    CHECK(call(READ, 0, PTR(&command), 1, 0) == 1 && command == 'G', 52);
    expect(dir, "original", "helios", 6, 54);
    expect(-100, "second", "second", 6, 58);
    expect(-100, SHARED "-renamed/second", "second", 6, 62);
    CHECK(call(CLOSE, dir, 0, 0, 0) == 0, 66);
    CHECK(call(CLOSE, 0, 0, 0, 0) == 0, 67);
    CHECK(call(CLOSE, 1, 0, 0, 0) == 0, 68);
#else
    CHECK(stack[0] == 2, 10);
    const char *phase = (const char *)stack[2];
    if (*phase == 'c') {
        unsigned char stat[24];
        unsigned char entries[80];
        CHECK(call(62, PTR(SHARED), 0755, 0, 0) == 0, 11);
        CHECK(call(62, PTR(SHARED), 0755, 0, 0) < 0, 110);
        CHECK(call(62, PTR(SHARED "/scratch-native"), 0700, 0, 0) == 0, 111);
        put(-100, SHARED "/original", "native", 6, 12);
        CHECK(call(61, PTR(SHARED "/original"), PTR(stat), 0, 0) == 0, 112);
        CHECK(stat[0] == 6 && stat[18] == 1, 113);
        CHECK(call(60, PTR(SHARED), PTR(entries), sizeof(entries), 0) == 1, 114);
        CHECK(entries[64] > 0 && entries[64] <= 64, 115);
        CHECK(call(148, PTR(SHARED), PTR(entries), sizeof(entries), 2) == 0, 119);
        CHECK(call(149, PTR(SHARED "/scratch-native"), PTR(SHARED "/original"), 0, 0) < 0, 120);
        CHECK(call(149, PTR(SHARED "/scratch-native"), PTR(SHARED "/scratch-native-renamed"), 0, 0) == 0, 116);
        CHECK(call(65, PTR(SHARED "/scratch-file"), 0, 0, 0) < 0, 117);
        CHECK(call(61, PTR(SHARED "/scratch-file"), PTR(stat), 0, 0) < 0, 118);
    } else if (*phase == 'r') {
        expect(-100, "original", "helios", 6, 16);
        expect(-100, "second", "second", 6, 20);
        CHECK(call(66, PTR(SHARED), PTR(SHARED "-renamed"), 0, 0) == 0, 24);

        CHECK(open_file(-100, "original", 02000000) == 3, 124);
        CHECK(open_file(-100, "second", 0) == 4, 125);
        char byte;
        CHECK(call(READ, 4, PTR(&byte), 1, 0) == 1 && byte == 's', 126);
        const char *const argv[] = {"/tmp/c2k3a-native", "exec", 0};
        call(31, PTR(argv[0]), PTR(argv), 0, 0);
        finish(127);
    } else {
        CHECK(*phase == 'e', 15);
        char byte;
        CHECK(call(READ, 3, PTR(&byte), 1, 0) < 0, 128);
        CHECK(call(READ, 4, PTR(&byte), 1, 0) == 1 && byte == 'e', 129);
        /* Exit with the surviving description installed. */
    }
#endif
    finish(0);
}

__asm__(".global _start\n_start:\nmov %rsp,%rdi\nand $-16,%rsp\ncall workload");

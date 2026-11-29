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
#ifdef HELIOS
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
static void expect_mounts(void)
{
    unsigned long stat[15];
    CHECK(call(137, PTR("/"), PTR(stat), 0, 0) == 0, 90);
    CHECK(stat[0] == 0x01021994 && stat[1] > 0 && stat[2] > 0
          && stat[3] <= stat[2] && stat[4] == stat[3], 91);
    CHECK(call(137, PTR("/boot/absent-c2k4b"), PTR(stat), 0, 0) == -2, 92);
    CHECK(call(137, PTR("/boot"), PTR(stat), 0, 0) == 0, 85);
    CHECK(stat[0] == 0x4d44 && stat[2] > 0 && stat[3] <= stat[2], 86);
    long fd = open_file(-100, "/proc/self/mountinfo", 0);
    CHECK(fd >= 0, 87);
    char buffer[1024];
    long length = call(READ, fd, PTR(buffer), sizeof(buffer), 0);
    CHECK(length > 0, 88);
    int found = 0;
    for (long i = 0; i + 6 < length; ++i) {
        if (buffer[i] == ' ' && buffer[i + 1] == '/' && buffer[i + 2] == 'b'
            && buffer[i + 3] == 'o' && buffer[i + 4] == 'o' && buffer[i + 5] == 't'
            && buffer[i + 6] == ' ')
            found = 1;
    }
    CHECK(found && call(CLOSE, fd, 0, 0, 0) == 0, 89);
}
#endif

__attribute__((used, noreturn)) void workload(long *stack)
{
#ifdef HELIOS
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

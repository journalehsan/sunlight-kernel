static long call(long number, long first, long second, long third)
{
    __asm__ volatile("syscall" : "+a"(number) : "D"(first), "S"(second), "d"(third)
                     : "rcx", "r11", "memory");
    return number;
}
#define PTR(value) ((long)(value))
#define CHECK(condition, code) do { if (!(condition)) call(60, code, 0, 0); } while (0)
struct vector { const char *base; unsigned long length; };
static char source[8192] __attribute__((aligned(4096)));
static char result[4096];

static void exercise(const char *path, int persistent)
{
    long fd = call(2, PTR(path), 0102 | 01000, 0600);
    CHECK(fd >= 0, 1);
    long alias = call(32, fd, 0, 0);
    CHECK(alias >= 0, 2);
    struct vector vectors[] = {{"a", 1}, {0, 0}, {source + 4095, 4097}};
    CHECK(call(20, alias, 0, 0) == 0, 3);
    CHECK(call(20, fd, PTR(vectors + 1), 1) == 0, 4);
    CHECK(call(20, fd, PTR(vectors), 3) == 4096, 5);
    CHECK(call(8, alias, 0, 1) == 4096, 6);
    CHECK(call(8, alias, 0, 0) == 0, 7);
    CHECK(call(0, fd, PTR(result), sizeof(result)) == sizeof(result), 8);
    CHECK(result[0] == 'a', 9);
    for (long index = 1; index < 4096; index++)
        CHECK(result[index] == source[4094 + index], 10);
    CHECK(call(3, alias, 0, 0) == 0 && call(3, fd, 0, 0) == 0, 11);
    fd = call(2, PTR(path), 02001, 0);
    CHECK(fd >= 0 && call(8, fd, 0, 0) == 0, 12);
    CHECK(call(20, fd, PTR(vectors), 1) == 1, 13);
    CHECK(call(8, fd, 0, 1) == 4097 && call(3, fd, 0, 0) == 0, 14);
    fd = call(2, PTR(path), 0, 0);
    CHECK(fd >= 0 && call(20, fd, PTR(vectors), 1) == -9, 15);
    if (!persistent) {
        CHECK(call(87, PTR(path), 0, 0) == 0, 16);
        CHECK(call(2, PTR(path), 0, 0) == -2, 17);
    }
    CHECK(call(8, fd, 4096, 0) == 4096, 18);
    CHECK(call(0, fd, PTR(result), 1) == 1 && result[0] == 'a', 19);
    CHECK(call(3, fd, 0, 0) == 0, 20);
}
void _start(void)
{
    for (long index = 0; index < 8192; index++)
        source[index] = (char)(index % 97);
    exercise("/tmp/vectors", 0);
    long fd = call(2, PTR("/tmp/closed"), 0101, 0600);
    CHECK(fd >= 0 && call(20, fd, 0, 1) == -14, 21);
    struct vector byte = {"X", 1};
    long limit = 1L << 30;
    CHECK(call(8, fd, limit, 0) == limit, 24);
    CHECK(call(20, fd, PTR(&byte), 1) == -28, 25);
    CHECK(call(8, fd, 0, 1) == limit && call(8, fd, 0, 2) == 0, 26);
    CHECK(call(3, fd, 0, 0) == 0 && call(87, PTR("/tmp/closed"), 0, 0) == 0, 22);
    CHECK(call(20, fd, 0, 0) == -9, 23);
    exercise("/state/users/0/VEC.BIN", 1);
    call(60, 0, 0, 0);
}

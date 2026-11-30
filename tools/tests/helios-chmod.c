static long call(long number, long first, long second, long third)
{
    __asm__ volatile("syscall" : "+a"(number) : "D"(first), "S"(second), "d"(third)
                     : "rcx", "r11", "memory");
    return number;
}

#define CHECK(test, code) do { if (!(test)) call(EXIT, code, 0, 0); } while (0)
#define PATH(name) ((long)(name))

#ifdef NATIVE
#define EXIT 20
void _start(void)
{
    CHECK(call(67, PATH("/tmp/perm/data"), 0644, 0) == 0, 1);
    CHECK(call(37, 101, 0, 0) == 0, 2);
    CHECK(call(67, PATH("/tmp/perm/data"), 0777, 0) < 0, 3);
    call(EXIT, 0, 0, 0);
}
#else
#define EXIT 60
void _start(void)
{
    unsigned int stat[36];
    CHECK(call(83, PATH("/tmp/perm"), 0755, 0) == 0, 1);
    long fd = call(2, PATH("/tmp/perm/data"), 0101, 0600);
    CHECK(fd >= 0, 2);
    CHECK(call(90, PATH("/tmp/perm/../perm/data"), 0640, 0) == 0, 3);
    CHECK(call(4, PATH("/tmp/perm/data"), (long)stat, 0) == 0, 4);
    CHECK((stat[6] & 07777) == 0640, 5);
    CHECK(call(5, fd, (long)stat, 0) == 0 && (stat[6] & 07777) == 0640, 6);
    CHECK(call(3, fd, 0, 0) == 0, 7);
    CHECK(call(90, PATH("/tmp/perm/"), 0751, 0) == 0, 8);
    CHECK(call(4, PATH("/tmp/perm"), (long)stat, 0) == 0 && (stat[6] & 07777) == 0751, 9);
    CHECK(call(90, PATH("/tmp/perm/data/"), 0700, 0) == -20, 10);
    CHECK(call(90, PATH("/tmp/perm/missing"), 0700, 0) == -2, 11);
    CHECK(call(90, PATH("/bin/git"), 0600, 0) == -30, 12);
    CHECK(call(90, PATH("/proc/self"), 0600, 0) == -30, 13);
    CHECK(call(88, PATH("data"), PATH("/tmp/perm/link"), 0) == -38, 14);
    CHECK(call(90, PATH("/tmp/perm/link"), 0777, 0) == -2, 15);
    CHECK(call(90, PATH("/mnt/GO.TXT"), 0600, 0) == -30, 16);
    call(EXIT, 0, 0, 0);
}
#endif

static long call(long n, long a, long b, long c, long d)
{
    register long r10 __asm__("r10") = d;
    __asm__ volatile("syscall" : "+a"(n) : "D"(a), "S"(b), "d"(c), "r"(r10)
                     : "rcx", "r11", "memory");
    return n;
}
#define P(value) ((long)(value))
#define C(n,a,b,c) call(n,a,b,c,0)
#ifdef HELIOS
enum { CLOSE=3, READ=0, WRITE=1, SEEK=8, EXIT=60, CLOCK=228, YIELD=24 };
#define NAME "helios"
#define PEER "native"
static inline long open_file(const char *path, long flags) { return call(257,-100,P(path),flags,0600); }
static long unlink_file(const char *path) { return C(87,P(path),0,0); }
#define LOG (0x8000000000000000UL | 99)
#else
enum { CLOSE=41, READ=42, WRITE=43, SEEK=44, EXIT=20, CLOCK=88, YIELD=21 };
#define NAME "native"
#define PEER "helios"
static inline long open_file(const char *path, long flags) { return C(40,P(path),flags,0600); }
static long unlink_file(const char *path) { return C(65,P(path),0,0); }
#define LOG 99
#endif
#define REPORT(msg) C(LOG,P(msg),sizeof(msg)-1,0)
static __attribute__((noreturn)) void finish(long code)
{
    C(EXIT,code,0,0);
    __builtin_trap();
}
#define REQUIRE(condition, error) do { if (!(condition)) finish(error); } while (0)
#ifdef LAUNCHER
static long spawn(const char *path)
{
    const char *argv[] = {path, 0};
    return C(39,P(path),P(argv),0);
}
static long wait_child(long pid)
{
    long result;
    do {
        result = C(32,pid,0,0);
    } while (result == -2);
    return result;
}
__attribute__((used,noreturn)) void measure(void)
{
    (void)open_file("/tmp/census-concurrent-baseline", 0);
    for (int cycle = 0; cycle < 2; ++cycle) {
        long native = spawn("/mnt/native.elf");
        REQUIRE(native > 0, 10);
        long helios = spawn("/mnt/helios.elf");
        REQUIRE(helios > 0, 11);
        REQUIRE(wait_child(native)==0, 12);
        REQUIRE(wait_child(helios)==0, 13);
        REQUIRE(unlink_file("/tmp/native-start")==0, 14);
        REQUIRE(unlink_file("/tmp/helios-start")==0, 15);
        REQUIRE(unlink_file("/tmp/native-live")==0, 16);
        REQUIRE(unlink_file("/tmp/helios-live")==0, 17);
        REQUIRE(unlink_file("/tmp/native-verified")==0, 18);
        REQUIRE(unlink_file("/tmp/helios-verified")==0, 19);
        (void)open_file("/tmp/census-concurrent-settled", 0);
        REPORT("[C2K8C5] concurrent cycle passed");
    }
    finish(0);
}
#else
static unsigned char page[4096];
static void barrier(const char *self, const char *peer)
{
    long fd = open_file(self, 0101);
    REQUIRE(fd >= 0 && C(CLOSE,fd,0,0)==0, 30);
    long start[2], now[2];
    REQUIRE(C(CLOCK,1,P(start),0)==0, 31);
    while ((fd = open_file(peer,0)) < 0) {
        REQUIRE(C(CLOCK,1,P(now),0)==0 && now[0]-start[0]<120, 32);
        C(YIELD,0,0,0);
    }
    REQUIRE(C(CLOSE,fd,0,0)==0, 33);
}
static unsigned char pattern(long ordinal, long index)
{
    return (unsigned char)(ordinal >> (8 * (index % 2))) ^ (unsigned char)index ^ NAME[0];
}
__attribute__((used,noreturn)) void measure(void)
{
    const char *path = "/tmp/" NAME "-parallel";
    long fd = open_file(path, 0102);
    REQUIRE(fd >= 0, 40);
    barrier("/tmp/" NAME "-start", "/tmp/" PEER "-start");
    for (long p=0; p<512; ++p) {
        for (long i=0; i<4096; ++i) page[i]=pattern(p,i);
        REQUIRE(C(WRITE,fd,P(page),4096)==4096, 41);
    }
    REPORT("[C2K8C5] " NAME " 512 data pages live");
    barrier("/tmp/" NAME "-live", "/tmp/" PEER "-live");
#ifndef HELIOS
    (void)open_file("/tmp/census-concurrent-peak", 0);
#endif
    REQUIRE(C(SEEK,fd,0,2)==512*4096 && C(SEEK,fd,0,0)==0, 42);
    for (long p=0; p<512; ++p) {
        REQUIRE(C(READ,fd,P(page),4096)==4096, 43);
        for (long i=0; i<4096; ++i) REQUIRE(page[i]==pattern(p,i), 44);
    }
    barrier("/tmp/" NAME "-verified", "/tmp/" PEER "-verified");
    long trunc = open_file(path, 01002);
    REQUIRE(trunc >= 0 && C(SEEK,fd,0,2)==0 && C(CLOSE,trunc,0,0)==0, 45);
    REQUIRE(C(WRITE,fd,P(page),4096)==4096, 46);
    REQUIRE(unlink_file(path)==0, 47);
    REQUIRE(open_file(path,0)<0, 48);
    REQUIRE(C(SEEK,fd,0,0)==0 && C(READ,fd,P(page),4096)==4096, 49);
    for (long i=0; i<4096; ++i) REQUIRE(page[i]==pattern(511,i), 50);
    REQUIRE(C(CLOSE,fd,0,0)==0, 51);
    REPORT("[C2K8C5] " NAME " readback truncate retained unlink and close passed");
    finish(0);
}
#endif
__asm__(".global _start\n_start:\n and $-16,%rsp\n call measure");

static long call(long n, long a, long b, long c)
{
    __asm__ volatile("syscall" : "+a"(n) : "D"(a), "S"(b), "d"(c)
                     : "rcx", "r11", "memory");
    return n;
}
enum { OPEN=40, CLOSE=41, READ=42, WRITE=43, SEEK=44, UNLINK=65, EXIT=20, LOG=99 };
#define P(value) ((long)(value))
#define REPORT(message) call(LOG, P(message), sizeof(message)-1, 0)
static __attribute__((noreturn)) void finish(long status)
{
    call(EXIT, status, 0, 0);
    __builtin_trap();
}
#define CHECK(test, status) do { if (!(test)) finish(status); } while (0)
#define SAMPLE(phase) CHECK(call(OPEN,P("/tmp/census-" phase),0,0)<0, 90)
#define PAGE 4096
static const char path[] = "/tmp/rollback.dat";
static unsigned char page[PAGE];

static unsigned char pattern(long ordinal, long index)
{
    return (unsigned char)((ordinal >> (8 * (index % 2))) + index);
}

static long prepare(long pages)
{
    long fd = call(OPEN,P(path),0102,0600);
    CHECK(fd>=0, 10);
    for (long p=0; p<pages; ++p) {
        for (long i=0; i<PAGE; ++i) page[i]=pattern(p,i);
        CHECK(call(WRITE,fd,P(page),PAGE)==PAGE, 11);
    }
    return fd;
}

static void verify(long fd, long pages)
{
    CHECK(call(SEEK,fd,0,2)==pages*PAGE && call(SEEK,fd,0,0)==0, 20);
    for (long p=0; p<pages; ++p) {
        CHECK(call(READ,fd,P(page),PAGE)==PAGE, 21);
        for (long i=0; i<PAGE; ++i) CHECK(page[i]==pattern(p,i), 22);
    }
    CHECK(call(READ,fd,P(page),1)==0, 23);
}

static void fault(long fd, long offset, const char *marker, long length)
{
    CHECK(call(SEEK,fd,offset,0)==offset, 30);
    long status = call(WRITE,fd,P(marker),length);
    if (status!=-13) {
        if (status>=0) REPORT("[C2K8C5] fault returned success");
        else REPORT("[C2K8C5] fault returned unexpected errno");
        finish(31);
    }
}

static void retry(long fd, long pages, long offset)
{
    CHECK(call(SEEK,fd,offset,0)==offset, 40);
    CHECK(call(WRITE,fd,P("R"),1)==1, 41);
    CHECK(call(SEEK,fd,0,2)==offset+1, 42);
    CHECK(call(SEEK,fd,pages*PAGE,0)==pages*PAGE, 43);
    long gap = offset-pages*PAGE;
    if (gap) CHECK(call(READ,fd,P(page),gap)==gap, 44);
    for (long i=0; i<gap; ++i) CHECK(page[i]==0, 45);
    CHECK(call(READ,fd,P(page),1)==1 && page[0]=='R', 46);
}

static void release(long fd)
{
    CHECK(call(UNLINK,P(path),0,0)==0, 50);
    CHECK(call(CLOSE,fd,0,0)==0, 51);
}

#define CASE(name, pages, extra) do { \
    long fd = prepare(pages); \
    SAMPLE(name "-before"); \
    fault(fd, ((pages)+(extra))*PAGE, "C2K8C5:" name, sizeof("C2K8C5:" name)-1); \
    SAMPLE(name "-failed"); \
    verify(fd,pages); \
    retry(fd,pages,((pages)+(extra))*PAGE); \
    SAMPLE(name "-retry"); \
    release(fd); \
    SAMPLE(name "-settled"); \
} while (0)

__attribute__((used,noreturn)) void measure(void)
{
    SAMPLE("fault-baseline");
    CASE("metadata",255,0);
    CASE("data",255,0);
    CASE("index",255,1);
    CASE("chunk",376,0);
    REPORT("[C2K8C5] native rollback verified");
    finish(0);
}
__asm__(".global _start\n_start:\n and $-16,%rsp\n call measure");

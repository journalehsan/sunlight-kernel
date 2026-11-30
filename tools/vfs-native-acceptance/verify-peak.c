static long call(long n, long a, long b, long c)
{
    __asm__ volatile("syscall" : "+a"(n) : "D"(a), "S"(b), "d"(c)
                     : "rcx", "r11", "memory");
    return n;
}
#define P(value) ((long)(value))
static __attribute__((noreturn)) void finish(long code)
{
    call(20,code,0,0);
    __builtin_trap();
}
static unsigned char page[4096];
__attribute__((used,noreturn)) void measure(void)
{
    #if defined(NATIVE_ONLY)
    static const char *paths[] = {"/tmp/native.dat"};
    #elif defined(HELIOS_ONLY)
    static const char *paths[] = {"/tmp/helios.dat"};
    #else
    static const char *paths[] = {"/tmp/native.dat", "/tmp/helios.dat"};
    #endif
    if (call(40,P("/tmp/census-matched-peak"),0,0)>=0) finish(10);
    for (int f=0; f<(int)(sizeof(paths)/sizeof(paths[0])); ++f) {
        long fd=call(40,P(paths[f]),0,0);
        if (fd<0 || call(44,fd,0,2)!=16777216 || call(44,fd,0,0)!=0) finish(20+f);
        for (long p=0; p<4096; ++p) {
            if (call(42,fd,P(page),4096)!=4096) finish(30+f);
            for (long i=0; i<4096; ++i)
                if (page[i]!=(unsigned char)((p >> (8 * (i % 2))) + i)) finish(40+f);
        }
        if (call(42,fd,P(page),1)!=0 || call(41,fd,0,0)!=0) finish(50+f);
    }
    static const char result[]="[C2K8C5] acquired verifier and read all live files at peak";
    call(99,P(result),sizeof(result)-1,0);
    finish(0);
}
__asm__(".global _start\n_start:\n and $-16,%rsp\n call measure");

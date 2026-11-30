static long call(long n, long a, long b, long c)
{
    __asm__ volatile("syscall" : "+a"(n) : "D"(a), "S"(b), "d"(c)
                     : "rcx", "r11", "memory");
    return n;
}
#define P(value) ((long)(value))
__attribute__((used,noreturn)) void measure(void)
{
    if (call(40,P("/tmp/native.dat"),0,0)>=0 || call(40,P("/tmp/helios.dat"),0,0)>=0)
        call(20,71,0,0);
    (void)call(40,P("/tmp/census-matched-settled"),0,0);
    call(20,0,0,0);
    __builtin_trap();
}
__asm__(".global _start\n_start:\n and $-16,%rsp\n call measure");

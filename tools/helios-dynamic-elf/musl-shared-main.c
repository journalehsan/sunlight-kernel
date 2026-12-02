#include <stdio.h>
extern int initialized;
extern int value(void);
int main(void) {
    if (initialized != 17 || value() != 26) return 1;
    initialized = 33;
    if (value() != 42) return 2;
    puts("qt05: DSO call, initialized data, BSS and relocation OK");
    return 42;
}

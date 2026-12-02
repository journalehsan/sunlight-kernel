#include <stdio.h>
int initialized = 17;
volatile unsigned char bss[8192];
int *relocated = &initialized;
__attribute__((constructor)) static void start(void) {
    puts("qt05: DSO constructor");
    if (bss[0] == 0) bss[0] = 9;
}
__attribute__((destructor)) static void finish(void) {
    puts("qt05: DSO destructor");
}
int value(void) {
    return relocated == &initialized && bss[8191] == 0 ? *relocated + bss[0] : -1;
}

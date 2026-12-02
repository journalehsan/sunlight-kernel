#include <signal.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

int main(int argc, char **argv)
{
    if (argc > 1 && strcmp(argv[1], "blocked") == 0) {
        sigset_t mask;
        sigemptyset(&mask);
        sigaddset(&mask, SIGABRT);
        if (sigprocmask(SIG_BLOCK, &mask, NULL) != 0)
            return 10;
    } else if (argc > 1 && strcmp(argv[1], "ignored") == 0) {
        if (signal(SIGABRT, SIG_IGN) == SIG_ERR)
            return 11;
    }
    static const char marker[] = "musl-abort: entering abort\n";
    if (write(STDOUT_FILENO, marker, sizeof(marker) - 1) < 0)
        return 12;
    abort();
}

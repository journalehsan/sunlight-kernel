static long syscall6(long number, long first, long second, long third,
                     long fourth, long fifth, long sixth)
{
    register long arg4 __asm__("r10") = fourth;
    register long arg5 __asm__("r8") = fifth;
    register long arg6 __asm__("r9") = sixth;
    __asm__ volatile("syscall" : "+a"(number)
                     : "D"(first), "S"(second), "d"(third), "r"(arg4), "r"(arg5), "r"(arg6)
                     : "rcx", "r11", "memory");
    return number;
}

#define CALL(number, first, second, third) syscall6(number, (long)(first), (long)(second), (long)(third), 0, 0, 0)

struct command {
    const char *output;
    int exit_code;
    const char *source;
    const char *destination;
    const char *object_id_file;
    const char *argv[16];
};

#include "sequence.h"

static void trace(unsigned index, char phase)
{
    char message[] = "[GIT06] step=000 phase=?\n";
    message[13] = '0' + index / 100 % 10;
    message[14] = '0' + index / 10 % 10;
    message[15] = '0' + index % 10;
    message[23] = phase;
    CALL(99, message, sizeof(message) - 1, 0);
}

void run(void)
{
    for (unsigned index = 0; index < sizeof(commands) / sizeof(commands[0]); index++) {
        const struct command *command = &commands[index];
        trace(index, 'B');
        if (command->source) {
            char bytes[4096];
            char object_path[128];
            const char *source = command->source;
            if (command->object_id_file) {
                char id[41];
                long id_fd = CALL(40, command->object_id_file, 0, 0);
                if (id_fd < 0 || CALL(42, id_fd, id, sizeof(id)) != sizeof(id) || id[40] != '\n')
                    CALL(20, index + 40, 0, 0);
                CALL(41, id_fd, 0, 0);
                unsigned length = 0;
                while (source[length] && length < sizeof(object_path) - 42) {
                    object_path[length] = source[length];
                    ++length;
                }
                for (int digit = 0; digit < 40; ++digit) {
                    if (digit == 2)
                        object_path[length++] = '/';
                    if (!((id[digit] >= '0' && id[digit] <= '9') ||
                          (id[digit] >= 'a' && id[digit] <= 'f')))
                        CALL(20, index + 40, 0, 0);
                    object_path[length++] = id[digit];
                }
                object_path[length] = 0;
                source = object_path;
            }
            long input = CALL(40, source, 0, 0);
            long size = input < 0 ? -1 : CALL(42, input, bytes, sizeof(bytes));
            long output = CALL(40, command->destination, 01101, 0600);
            if (size < 0 || size == sizeof(bytes) || output < 0 ||
                CALL(43, output, bytes, size) != size)
                CALL(20, index + 40, 0, 0);
            CALL(41, input, 0, 0);
            CALL(41, output, 0, 0);
            trace(index, 'E');
            continue;
        }
        long output = command->output ? CALL(40, command->output, 0101, 0600) : -1;
        if (command->output && output < 0)
            CALL(20, index + 40, 0, 0);
        long child = syscall6(39, (long)command->argv[0], (long)command->argv,
                              output, -1, output, 0x53554e535444494f);
        if (output >= 0)
            CALL(41, output, 0, 0);
        if (child <= 0)
            CALL(20, index + 40, 0, 0);
        long status;
        do {
            status = CALL(32, child, 0, 0);
        } while (status == -2);
        if (status != command->exit_code)
            CALL(20, index + 40, 0, 0);
        trace(index, 'E');
    }
    CALL(43, 1, "Git sequence complete\n", 22);
    CALL(20, 0, 0, 0);
}

__asm__(".global _start\n_start:\nandq $-16, %rsp\ncall run\nud2");

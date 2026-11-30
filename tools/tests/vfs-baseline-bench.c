/* Standalone measurement executable for Native and Helios on disposable FAT. */
static long syscall4(long number, long first, long second, long third, long fourth)
{
    register long arg4 __asm__("r10") = fourth;
    __asm__ volatile("syscall" : "+a"(number)
                     : "D"(first), "S"(second), "d"(third), "r"(arg4)
                     : "rcx", "r11", "memory");
    return number;
}

#ifdef HELIOS
enum { OPEN = 257, CLOSE = 3, READ = 0, WRITE = 1, SEEK = 8,
       GETPID = 39, STAT = 4, LIST = 217, SYNC = 74, CLOCK = 228, EXIT = 60 };
#define PREFIX "helios"
#else
enum { OPEN = 40, CLOSE = 41, READ = 42, WRITE = 43, SEEK = 44,
       GETPID = 33, STAT = 61, LIST = 60, SYNC = 153, CLOCK = 88, EXIT = 20 };
#define PREFIX "native"
#endif

#define PTR(value) ((long)(value))
#define CALL(number, first, second, third) syscall4(number, first, second, third, 0)
#ifndef BENCH_DIR
#define BENCH_DIR "/state/users/0"
#endif
#define FILE_PATH BENCH_DIR "/" PREFIX ".dat"
#ifdef BOUNDED
static volatile unsigned long cpu_result;
#endif
static char page[4096];
#ifndef WRITE_BOUNDARY
static long metadata[512];
#endif

static long open_file(const char *path, long flags)
{
#ifdef HELIOS
    return syscall4(OPEN, -100, PTR(path), flags, 0644);
#else
    return CALL(OPEN, PTR(path), flags, 0644);
#endif
}

static long nanoseconds(void)
{
    long pair[2];
    if (CALL(CLOCK, 1, PTR(pair), 0) != 0)
        return -1;
    return pair[0] * 1000000000L + pair[1];
}

static char *number(char *out, long value)
{
    if (value < 0) {
        *out++ = '-';
        value = -value;
    }
    char digits[24];
    int count = 0;
    do {
        digits[count++] = '0' + value % 10;
    } while ((value /= 10) != 0);
    while (count)
        *out++ = digits[--count];
    return out;
}

static void emit(int workload, int sample, long count, long bytes, long elapsed, long status)
{
    char line[160];
    char *out = line;
    const long fields[] = {workload, sample, count, bytes, elapsed, status};
    for (unsigned index = 0; index < sizeof(fields) / sizeof(*fields); ++index) {
        if (index)
            *out++ = ',';
        out = number(out, fields[index]);
    }
    *out++ = '\n';
    CALL(WRITE, 1, PTR(line), out - line);
}

#ifndef WRITE_BOUNDARY
static long batch(int workload, long count, long file, long directory)
{
    for (long index = 0; index < count; ++index) {
        long result;
        long expected = 0;
        switch (workload) {
        case 0:
            result = CALL(GETPID, 0, 0, 0);
            if (result > 0)
                continue;
            break;
        case 1:
            result = open_file(FILE_PATH, 0);
            if (result >= 0)
                result = CALL(CLOSE, result, 0, 0);
            break;
        case 2:
            expected = sizeof(page);
            result = CALL(WRITE, file, PTR(page), expected);
            break;
        case 3:
            expected = sizeof(page);
            result = CALL(READ, file, PTR(page), expected);
            break;
        case 4:
            result = CALL(STAT, PTR(FILE_PATH), PTR(metadata), 0);
            break;
        case 5:
#ifdef HELIOS
            result = CALL(SEEK, directory, 0, 0);
            if (result == 0)
                result = CALL(LIST, directory, PTR(metadata), sizeof(metadata));
#else
            (void)directory;
#ifdef BOUNDED
            result = CALL(LIST, PTR(BENCH_DIR), PTR(metadata), sizeof(metadata));
#else
            result = CALL(LIST, PTR("/mnt"), PTR(metadata), sizeof(metadata));
#endif
#endif
            if (result > 0)
                continue;
            break;
        default:
            result = CALL(SYNC, file, 0, 0);
            break;
        }
        if (result != expected || workload == 5 || workload == 0)
            return result < 0 ? result : -1000;
    }
    return 0;
}
#endif

#ifdef WRITE_BOUNDARY
#ifdef REGION_PROBE
static char pattern(unsigned long ordinal, unsigned long index)
{
    return (char)((ordinal >> (8 * (index % 2))) + index);
}
#endif

__attribute__((used, noreturn)) void measure(void)
{
#if defined(REUSE_PROBE)
    const long ends[] = {512};
#elif defined(REGION_PROBE)
#ifdef ISOLATED_GROWTH
    const long ends[] = {256, 512, 1024, 2048, 4096};
#else
    const long ends[] = {256, 512, 1024, 4096};
#endif
#else
    const long ends[] = {4, 64, 192, 256};
#endif
    long file = open_file(FILE_PATH, 02 | 0100 | 01000);
    long returned = 0;
    long bytes = 0;
    long status = file < 0 ? file : 0;
    long start = nanoseconds();
    for (unsigned batch_index = 0; status == 0 && batch_index < sizeof(ends) / sizeof(*ends);
         ++batch_index) {
        while (returned < ends[batch_index]) {
#ifdef REGION_PROBE
            for (unsigned index = 0; index < sizeof(page); ++index)
                page[index] = pattern(returned, index);
#else
            emit(10, batch_index, returned + 1, sizeof(page), nanoseconds() - start, 0);
#endif
            long result = CALL(WRITE, file, PTR(page), sizeof(page));
            if (result > 0)
                bytes += result;
#ifndef REGION_PROBE
            emit(11, batch_index, returned + 1, result, nanoseconds() - start, 0);
#endif
            if (result != sizeof(page)) {
                status = result < 0 ? result : -1000;
                break;
            }
            ++returned;
        }
        long extent = CALL(SEEK, file, 0, 2);
#ifndef REGION_PROBE
        long sync = CALL(SYNC, file, 0, 0);
#endif
        emit(12, batch_index, returned, bytes, nanoseconds() - start, status);
#ifdef REGION_PROBE
        long verified = 0;
#ifdef ISOLATED_GROWTH
        long write_status = status;
        status = 0;
        emit(15, batch_index, returned, extent, nanoseconds() - start, 0);
#endif
        if (!status && (extent != bytes || CALL(SEEK, file, 0, 0) != 0))
            status = -1001;
        while (!status && verified < returned) {
            if (CALL(READ, file, PTR(page), sizeof(page)) != sizeof(page)) {
                status = -1002;
                break;
            }
            for (unsigned index = 0; index < sizeof(page); ++index) {
                if (page[index] != pattern(verified, index)) {
                    status = -1003;
                    break;
                }
            }
            if (!status)
                ++verified;
        }
        if (!status && CALL(SEEK, file, 0, 2) != bytes)
            status = -1001;
        emit(13, batch_index, verified, verified * sizeof(page), nanoseconds() - start, status);
#ifdef ISOLATED_GROWTH
        if (!status)
            status = write_status;
#endif
#else
        emit(13, batch_index, returned, extent, nanoseconds() - start, sync);
        if (extent != bytes)
            status = -1001;
#endif
    }
    long closed = file < 0 ? file : CALL(CLOSE, file, 0, 0);
    emit(14, 0, returned, bytes, nanoseconds() - start, status ? status : closed);
    CALL(EXIT, status || closed ? 1 : 0, 0, 0);
    __builtin_trap();
}
#else
__attribute__((used, noreturn)) void measure(void)
{
#ifdef BOUNDED
    const long counts[] = {100000, 64, 4, 4, 32, 16, 8, 5000000};
#else
    const long counts[] = {500000, 1000, 256, 256, 2000, 500, 16};
#endif
    long file = open_file(FILE_PATH, 02 | 0100 | 01000);
    long directory = -1;
#ifdef HELIOS
#ifdef BOUNDED
    directory = open_file(BENCH_DIR, 0200000);
#else
    directory = open_file("/mnt", 0200000);
#endif
#endif
    if (file < 0) {
        emit(-1, 0, 0, 0, 0, file);
        CALL(EXIT, 1, 0, 0);
        __builtin_trap();
    }
    for (unsigned workload = 0; workload < sizeof(counts) / sizeof(*counts); ++workload) {
        for (int sample = -2; sample < 5; ++sample) {
            long status = 0;
            if (workload == 2 || workload == 3)
                status = CALL(SEEK, file, 0, 0);
            long start = nanoseconds();
            long completed = 0;
#ifdef BOUNDED
            if (workload == 7) {
                unsigned long value = 1;
                for (; completed < counts[workload]; ++completed)
                    value = value * 6364136223846793005UL + 1;
                cpu_result = value;
            } else if (status == 0 && start >= 0) {
                for (; completed < counts[workload]; ++completed) {
                    status = batch(workload, 1, file, directory);
                    if (status)
                        break;
                }
            }
#else
            if (status == 0 && start >= 0) {
                status = batch(workload, counts[workload], file, directory);
                completed = counts[workload];
            }
#endif
            long end = nanoseconds();
            emit(workload, sample, completed,
                 (workload == 2 || workload == 3) ? sizeof(page) : 0,
                 start < 0 || end < start ? -1 : end - start, status);
            if (status != 0)
                break;
        }
    }
    if (directory >= 0)
        CALL(CLOSE, directory, 0, 0);
    long closed = CALL(CLOSE, file, 0, 0);
    CALL(EXIT, closed == 0 ? 0 : 2, 0, 0);
    __builtin_trap();
}
#endif

__asm__(".global _start\n_start:\n and $-16,%rsp\n call measure");

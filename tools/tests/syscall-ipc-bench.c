/* Freestanding x86-64 benchmark for the ordinary Native and Helios ABIs. */
#include <stdint.h>

#ifdef HELIOS
#define NATIVE (UINT64_C(1) << 63)
enum { READ = 0, CLOCK = 228, EXIT = 60, PID = 39 };
#else
#define NATIVE UINT64_C(0)
enum { READ = 42, WRITE = 43, CLOCK = 88, EXIT = 20, PID = 33 };
#endif

enum { YIELD = 21, MONOTONIC_MS = 86, LOG = 99, SAMPLES = 9 };
#define PTR(p) ((uint64_t)(uintptr_t)(p))

static long call4(uint64_t num, uint64_t a, uint64_t b, uint64_t c, uint64_t d)
{
    register uint64_t fourth __asm__("r10") = d;
    __asm__ volatile("syscall" : "+a"(num) : "D"(a), "S"(b), "d"(c), "r"(fourth)
                     : "rcx", "r11", "memory");
    return (long)num;
}

static long call(uint64_t num, uint64_t a, uint64_t b, uint64_t c)
{
    return call4(num, a, b, c, 0);
}

static _Noreturn void finish(int status)
{
    call(EXIT, status, 0, 0);
    __builtin_trap();
}

#if !defined(IPC_SERVER) || defined(IPC_DIAGNOSTICS)
static void log_line(const char *line, unsigned length)
{
    call(NATIVE | LOG, PTR(line), length, 0);
}

#ifndef IPC_SERVER
static uint64_t now(void)
{
    uint64_t time[2];
    if (call(CLOCK, 1, PTR(time), 0) != 0)
        finish(10);
    return time[0] * UINT64_C(1000000000) + time[1];
}
#endif

static char *decimal(char *out, uint64_t value)
{
    char digits[20];
    unsigned count = 0;
    do {
        digits[count++] = '0' + value % 10;
    } while ((value /= 10) != 0);
    while (count)
        *out++ = digits[--count];
    return out;
}

#ifndef IPC_SERVER
static void record(unsigned workload, unsigned worker, unsigned sample,
                   unsigned count, uint64_t start, uint64_t end)
{
    char line[128] = "[SYSCALL-IPC-BENCH]";
    char *out = line + sizeof("[SYSCALL-IPC-BENCH]") - 1;
    const uint64_t fields[] = {workload, worker, sample, count, start, end};
    for (unsigned i = 0; i < sizeof(fields) / sizeof(fields[0]); i++) {
        *out++ = ' ';
        out = decimal(out, fields[i]);
    }
    log_line(line, out - line);
}
#endif

#endif

#if defined(IPC_SERVER) || defined(IPC_CLIENT)
#ifndef IPC_LOAD_SECONDS
#define IPC_LOAD_SECONDS 15
#endif

enum { IPC_CALL = 1, IPC_REPLY = 2, IPC_RECV = 4, IPC_DEADLINE = 8,
       ENDPOINT_CREATE = 10, ENDPOINT_BIND = 11, WOULD_BLOCK = 3,
       PING = 0x5100, STOP = 0x5101,
       BATCH = 512 };

struct message {
    uint64_t label, words, first, second;
};

static unsigned ipc(uint64_t number, uint64_t token, struct message *msg)
{
    uint64_t label = msg->label, words = msg->words;
    register uint64_t first __asm__("r8") = msg->first;
    register uint64_t second __asm__("r9") = msg->second;
    __asm__ volatile("syscall"
                     : "+a"(number), "+D"(label), "+S"(token), "+d"(words),
                       "+r"(first), "+r"(second)
                     :
                     : "rcx", "r10", "r11", "r12", "r13", "r14", "memory");
    if (!number)
        *msg = (struct message){label, words, first, second};
    return (unsigned)number;
}

#ifdef IPC_DIAGNOSTICS
static unsigned attempts, yields;
#ifdef IPC_PARK
static unsigned immediate;
static unsigned skip_yield;
#endif

static void report_transitions(void)
{
#ifdef IPC_SERVER
    char line[96] = "[IPC-REPLAY] server ";
#else
    char line[96] = "[IPC-REPLAY] client ";
#endif
    char *out = decimal(line + sizeof("[IPC-REPLAY] client ") - 1, attempts);
    *out++ = ' ';
    out = decimal(out, yields);
#ifdef IPC_PARK
    *out++ = ' ';
    out = decimal(out, immediate);
#endif
    log_line(line, out - line);
}
#endif

#ifdef IPC_TAILS
enum { STAMP = 167, TAIL_COUNT = 256 };
struct stamp { uint64_t cpu, epoch, ns, hz, ppm, flags, spread; };
struct interval { struct stamp start, end; };
static struct interval samples[3][TAIL_COUNT];
static unsigned recorded[3];

static struct stamp stamp(unsigned calibrate)
{
    struct stamp value = {0};
    if (call(STAMP, PTR(&value), calibrate, 0) || !value.epoch || !value.hz ||
        value.ppm > 20000)
        finish(41);
    return value;
}

static void report_tails(void)
{
    for (unsigned kind = 0; kind < 3; ++kind) {
        for (unsigned index = 0; index < recorded[kind]; ++index) {
            struct interval *pair = &samples[kind][index];
#ifdef IPC_SERVER
            char line[160] = "[IPC-TAIL] server";
#else
            char line[160] = "[IPC-TAIL] client";
#endif
            char *out = line + sizeof("[IPC-TAIL] client") - 1;
            uint64_t fields[] = {kind, index, pair->start.cpu, pair->end.cpu,
                pair->start.epoch, pair->end.epoch, pair->start.ns, pair->end.ns};
            for (unsigned field = 0; field < sizeof(fields)/sizeof(fields[0]); ++field) {
                *out++ = ' ';
                out = decimal(out, fields[field]);
            }
            log_line(line, out - line);
        }
    }
}
#endif

static unsigned blocking_ipc(unsigned number, uint64_t token, struct message *msg)
{
    unsigned result;
#ifdef IPC_PARK
    unsigned retries = 0;
#endif
#ifdef IPC_TAILS
    static unsigned operations;
    unsigned sample = ++operations > BATCH && recorded[0] < TAIL_COUNT;
    if (sample) {
        struct interval *empty = &samples[2][recorded[2]++];
        empty->start = stamp(0);
        empty->end = stamp(0);
        samples[0][recorded[0]].start = stamp(0);
    }
#endif
#ifdef IPC_DIAGNOSTICS
    ++attempts;
#endif
    while ((result = ipc(number, token, msg)) == WOULD_BLOCK) {
#ifdef IPC_DIAGNOSTICS
        ++attempts;
#ifdef IPC_PARK
        if (skip_yield && ++retries == 1) {
            ++immediate;
            continue;
        }
#endif
        ++yields;
#endif
#ifdef IPC_TAILS
        struct interval *wait = operations > BATCH + TAIL_COUNT && recorded[1] < TAIL_COUNT ?
            &samples[1][recorded[1]++] : 0;
        if (wait)
            wait->start = stamp(0);
#endif
        call(YIELD, 0, 0, 0);
#ifdef IPC_TAILS
        if (wait)
            wait->end = stamp(0);
#endif
    }
#ifdef IPC_TAILS
    if (sample)
        samples[0][recorded[0]++].end = stamp(0);
#endif
    return result;
}

#ifdef IPC_TERMINALS
static _Noreturn void terminal_case(unsigned mode, uint64_t endpoint)
{
    struct message msg = {0};
#ifdef IPC_SERVER
    for (;;) {
        if (blocking_ipc(IPC_RECV, endpoint, &msg))
            finish(42);
        if (msg.label == STOP) {
            if (ipc(IPC_REPLY, 0, &msg))
                finish(43);
            finish(0);
        }
        if (msg.label != PING || msg.words != 1)
            finish(44);
        if (mode == 'x')
            finish(0);
        while ((uint64_t)call(MONOTONIC_MS, 0, 0, 0) < msg.first + 20)
            call(YIELD, 0, 0, 0);
        if (ipc(IPC_REPLY, 0, &msg))
            finish(45);
    }
#else
    uint64_t deadline = call(MONOTONIC_MS, 0, 0, 0) + (mode == 'x' ? 5000 : 300);
    msg = (struct message){PING, 1, deadline, 0};
    if (call(IPC_DEADLINE, deadline, 0, 0))
        finish(46);
    unsigned result = ipc(IPC_CALL, endpoint, &msg);
    if (result != WOULD_BLOCK)
        finish(47);
    if (mode == 'c' && call(7, 0, 0, 0))
        finish(48);
    result = blocking_ipc(IPC_CALL, endpoint, &msg);
    if (!(mode == 'x' ? result == 10 : mode == 'c' ? result == 9 || result == 8 : result == 8))
        finish(49);
    if (mode != 'x') {
        msg = (struct message){STOP, 1, 0, 0};
        if (call(IPC_DEADLINE, call(MONOTONIC_MS, 0, 0, 0) + 5000, 0, 0) ||
            blocking_ipc(IPC_CALL, endpoint, &msg) || msg.label != STOP)
            finish(50);
    }
    char line[48] = "[IPC-TERMINAL] ";
    char *out = decimal(line + sizeof("[IPC-TERMINAL] ") - 1, result);
    log_line(line, out - line);
    finish(0);
#endif
}
#endif

__attribute__((used)) static _Noreturn void measure(uint64_t argc, char **argv)
{
#ifdef IPC_TERMINALS
    if (argc != 2 || (argv[1][0] != 'c' && argv[1][0] != 'd' && argv[1][0] != 'x'))
        finish(51);
#endif
#ifdef IPC_PARK
    skip_yield = argc > 1 && argv[1][0] == 'p';
#endif
#ifdef IPC_SERVER
#ifdef IPC_TAILS
    stamp(1);
#endif
#ifdef IPC_DIAGNOSTICS
    if (argc > 1 && argv[1][0] == 'w') {
        for (unsigned index = 0; index < 256; ++index) {
            uint64_t owner = call(ENDPOINT_CREATE, 0, 0, 0);
            if (!owner || !call(ENDPOINT_BIND, owner, 0, 0))
                finish(40);
        }
    }
#endif
    (void)argc;
    (void)argv;
    uint64_t endpoint = call(ENDPOINT_CREATE, 0, 0, 0);
    if (!endpoint)
        finish(20);
    /* The pipeline gives the client a dedicated pipe for the derived SEND token. */
    uint64_t send = call(ENDPOINT_BIND, endpoint, 0, 0);
    if (!send || call(WRITE, 1, PTR(&send), sizeof(send)) != sizeof(send))
        finish(21);
#ifdef IPC_TERMINALS
    terminal_case(argv[1][0], endpoint);
#endif
    for (;;) {
        struct message msg = {0};
        if (blocking_ipc(IPC_RECV, endpoint, &msg) ||
            (msg.label != PING && msg.label != STOP) || msg.words != 1)
            finish(22);
        if (ipc(IPC_REPLY, 0, &msg))
            finish(23);
        if (msg.label == STOP) {
#ifdef IPC_TAILS
            report_tails();
#endif
#ifdef IPC_DIAGNOSTICS
            report_transitions();
#endif
            finish(0);
        }
    }
#else
    uint64_t endpoint;
    if (call(READ, 0, PTR(&endpoint), sizeof(endpoint)) != sizeof(endpoint) || !endpoint)
        finish(24);
#ifdef IPC_TERMINALS
    terminal_case(argv[1][0], endpoint);
#endif

    unsigned load = argc > 1 && argv[1][0] == 'l';
    uint64_t load_start = now();
    if (load && call(WRITE, 1, PTR("R"), 1) != 1)
        finish(28);
    unsigned sequence = 0;
    for (unsigned batch = 0; load || batch < 2 * (SAMPLES + 1); batch++) {
        unsigned bounded = !load && batch > SAMPLES;
        unsigned sample = batch % (SAMPLES + 1);
        uint64_t start = now();
        for (unsigned index = 0; index < BATCH; index++) {
            struct message msg = {PING, 1, ++sequence, 0};
            if (bounded && call(IPC_DEADLINE, call(MONOTONIC_MS, 0, 0, 0) + 5000, 0, 0))
                finish(25);
            if (blocking_ipc(IPC_CALL, endpoint, &msg) ||
                msg.label != PING || msg.words != 1 || msg.first != sequence)
                finish(26);
        }
        uint64_t end = now();
        if (load && end - load_start >= IPC_LOAD_SECONDS * UINT64_C(1000000000)) {
            record(10, 0, 0, sequence, load_start, end);
            break;
        }
        if (!load && sample)
            record(8 + bounded, 0, sample - 1, BATCH, start, end);
    }
    struct message stop = {STOP, 1, 0, 0};
    if (blocking_ipc(IPC_CALL, endpoint, &stop) || stop.label != STOP)
        finish(27);
#ifdef IPC_TAILS
    report_tails();
#endif
#ifdef IPC_DIAGNOSTICS
    report_transitions();
#endif
    finish(0);
#endif
}

#else
enum { BATCH = 50000 };
#ifdef HELIOS
enum { FUTEX = 202 };
#else
enum { FUTEX = 155 };
#endif
static unsigned worker_done;
static uint64_t leader;
_Alignas(16) static unsigned char worker_stack[65536];
#ifndef HELIOS
_Alignas(16) static unsigned char worker_tls[64];
#endif

static void identity(unsigned worker, unsigned number, unsigned selector,
                     unsigned workload, long expected)
{
    if (call(number, selector, 0, 0) != expected)
        finish(30);
    for (unsigned sample = 0; sample <= SAMPLES; sample++) {
        uint64_t start = now();
        long last = 0;
        for (unsigned i = 0; i < BATCH; i++)
            last = call(number, selector, 0, 0);
        uint64_t end = now();
        if (last != expected)
            finish(31);
        if (sample)
            record(workload, worker, sample - 1, BATCH, start, end);
    }
}

static void identities(unsigned worker)
{
#ifdef HELIOS
    long tid = call(186, 0, 0, 0);
    if (tid <= 0 || (tid != (long)leader) != worker)
        finish(32);
    identity(worker, PID, 0, 2, leader);
    identity(worker, 186, 0, 3, tid);
    const unsigned uid = 102, gid = 104;
#else
    long tid = call(PID, 0, 0, 0);
    if (tid <= 0 || (tid != (long)leader) != worker ||
        call(178, 2, 0, 0) != tid)
        finish(32);
    identity(worker, PID, 0, 0, tid);
    identity(worker, 178, 0, 1, leader);
    const unsigned uid = 35, gid = 36;
#endif
    long expected_uid = call(uid, 0, 0, 0);
    long expected_gid = call(gid, 0, 0, 0);
    if (expected_uid < 0 || expected_gid < 0)
        finish(33);
    identity(worker, uid, 0, 4, expected_uid);
    identity(worker, gid, 0, 5, expected_gid);
}

__attribute__((used)) static _Noreturn void worker(void)
{
    identities(1);
    __atomic_store_n(&worker_done, 1, __ATOMIC_RELEASE);
    if (call(FUTEX, PTR(&worker_done), 1, 1) < 0)
        finish(37);
    finish(0);
}

#ifdef HELIOS
/* The child returns from clone on its new stack. Enter C with SysV alignment. */
extern long start_worker(void *stack);
__asm__(".text\nstart_worker:\n mov %rdi,%rsi\n mov $0x10f00,%edi\n"
        " mov $56,%eax\n syscall\n test %rax,%rax\n jnz 1f\n call worker\n1: ret");
#else
extern void native_worker_entry(void);
__asm__(".text\nnative_worker_entry:\n call worker");
#endif

__attribute__((used)) static _Noreturn void measure(uint64_t argc, char **argv)
{
    if (argc > 1 && argv[1][0] == 'l') {
        char ready;
        if (call(READ, 0, PTR(&ready), 1) != 1 || ready != 'R')
            finish(36);
    }
    long pid = call(PID, 0, 0, 0);
    if (pid <= 0)
        finish(34);
    leader = pid;
    identities(0);
#ifdef HELIOS
    long tid = start_worker(worker_stack + sizeof(worker_stack));
#else
    uint64_t *startup = (uint64_t *)(worker_stack + sizeof(worker_stack) - 16);
    startup[0] = PTR(worker);
    startup[1] = 0;
    long tid = call(22, PTR(native_worker_entry), PTR(startup), PTR(worker_tls));
#endif
    if (tid <= 0)
        finish(35);
    while (!__atomic_load_n(&worker_done, __ATOMIC_ACQUIRE)) {
#ifdef HELIOS
        long result = call4(FUTEX, PTR(&worker_done), 0, 0, 0);
        if (result != 0 && result != -11)
            finish(38);
#else
        long result = call4(FUTEX, PTR(&worker_done), 0, 0,
                            now() + UINT64_C(60000000000));
        if (result == 0)
            result = call(FUTEX, PTR(&worker_done), 2, 0);
        if (result != 0 && result != 1)
            finish(38);
#endif
    }
    finish(0);
}
#endif

__asm__(".global _start\n_start:\n mov (%rsp),%rdi\n lea 8(%rsp),%rsi\n"
        " and $-16,%rsp\n call measure");

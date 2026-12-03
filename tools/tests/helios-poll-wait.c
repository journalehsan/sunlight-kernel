#define _GNU_SOURCE
#include <errno.h>
#include <poll.h>
#include <pthread.h>
#include <signal.h>
#include <stdio.h>
#include <sys/socket.h>
#include <time.h>
#include <unistd.h>

static int pair[2];
static pthread_t caller;
static volatile sig_atomic_t caught;
static void handler(int signo) { caught = signo; }

static void *produce(void *signal_only)
{
    struct timespec delay = {.tv_nsec = 150000000};
    while (nanosleep(&delay, &delay) && errno == EINTR) {}
    if (signal_only)
        pthread_kill(caller, SIGUSR1);
    else
        (void)write(pair[1], "a", 1);
    return NULL;
}

#define CHECK(expr) do { if (!(expr)) { perror(#expr); return __LINE__; } } while (0)

int main(void)
{
    CHECK(socketpair(AF_UNIX, SOCK_STREAM, 0, pair) == 0);
    struct pollfd watch[] = {{pair[0], POLLIN, 0}, {-1, POLLIN, 0}, {pair[1], POLLOUT, 0}};
    CHECK(poll(watch, 3, 0) == 1 && !watch[0].revents && !watch[1].revents
          && watch[2].revents == POLLOUT);
    struct timespec start, end;
    CHECK(clock_gettime(CLOCK_MONOTONIC, &start) == 0);
    CHECK(poll(watch, 1, 50) == 0 && !watch[0].revents);
    CHECK(clock_gettime(CLOCK_MONOTONIC, &end) == 0);
    CHECK((end.tv_sec - start.tv_sec) * 1000000000L + end.tv_nsec - start.tv_nsec >= 50000000L);
    for (int finite = 0; finite < 2; ++finite) {
        pthread_t writer;
        CHECK(pthread_create(&writer, NULL, produce, NULL) == 0);
        struct timespec limit = {.tv_sec = 2};
        CHECK(ppoll(watch, 1, finite ? &limit : NULL, NULL) == 1 && watch[0].revents == POLLIN);
        CHECK(poll(watch, 3, 0) == 2 && watch[0].revents == POLLIN && watch[2].revents == POLLOUT);
        char value;
        CHECK(read(pair[0], &value, 1) == 1 && value == 'a');
        CHECK(pthread_join(writer, NULL) == 0);
    }
    CHECK(close(pair[1]) == 0);
    CHECK(poll(watch, 3, 0) == 2 && (watch[0].revents & (POLLHUP | POLLIN)) == (POLLHUP | POLLIN)
          && watch[2].revents == POLLNVAL);
    caller = pthread_self();
    struct sigaction action = {.sa_handler = handler};
    sigemptyset(&action.sa_mask);
    CHECK(sigaction(SIGUSR1, &action, NULL) == 0);
    pthread_t sender;
    CHECK(pthread_create(&sender, NULL, produce, &caller) == 0);
    struct timespec bound = {.tv_sec = 2};
    CHECK(ppoll(NULL, 0, &bound, NULL) == -1 && errno == EINTR && caught == SIGUSR1);
    CHECK(pthread_join(sender, NULL) == 0);
    CHECK(close(pair[0]) == 0);
    return 0;
}

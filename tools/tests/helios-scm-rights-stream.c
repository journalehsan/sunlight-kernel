#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/socket.h>
#include <unistd.h>

#define CHECK(expr) do { if (!(expr)) { \
    fprintf(stderr, "[RIGHTS-TEST] line %d: %s (errno=%d)\n", __LINE__, #expr, errno); \
    return 1; \
} } while (0)

union control {
    struct cmsghdr align;
    unsigned char bytes[CMSG_SPACE(sizeof(int))];
};

static ssize_t transmit(int socket, struct iovec *iov, size_t count, const int *fd)
{
    union control control = {0};
    struct msghdr msg = { .msg_iov = iov, .msg_iovlen = count };
    if (fd) {
        msg.msg_control = control.bytes;
        msg.msg_controllen = CMSG_LEN(sizeof(*fd));
        struct cmsghdr *header = CMSG_FIRSTHDR(&msg);
        header->cmsg_len = msg.msg_controllen;
        header->cmsg_level = SOL_SOCKET;
        header->cmsg_type = SCM_RIGHTS;
        memcpy(CMSG_DATA(header), fd, sizeof(*fd));
    }
    return sendmsg(socket, &msg, MSG_DONTWAIT | MSG_NOSIGNAL);
}

static ssize_t receive(int socket, struct iovec *iov, size_t count, int *fd, int flags)
{
    union control control = {0};
    struct msghdr msg = { .msg_iov = iov, .msg_iovlen = count,
        .msg_control = control.bytes, .msg_controllen = sizeof(control.bytes) };
    *fd = -1;
    ssize_t bytes = recvmsg(socket, &msg, flags);
    if (bytes <= 0)
        return bytes;
    struct cmsghdr *header = CMSG_FIRSTHDR(&msg);
    if ((msg.msg_flags & MSG_CTRUNC) || (header &&
            (header->cmsg_level != SOL_SOCKET || header->cmsg_type != SCM_RIGHTS ||
             header->cmsg_len != CMSG_LEN(sizeof(*fd))))) {
        errno = EINVAL;
        return -1;
    }
    if (header)
        memcpy(fd, CMSG_DATA(header), sizeof(*fd));
    return bytes;
}

static int backing(void)
{
    int fd = memfd_create("rights-pattern", MFD_CLOEXEC | MFD_ALLOW_SEALING);
    if (fd < 0)
        return -1;
    if (fcntl(fd, F_ADD_SEALS, F_SEAL_SEAL | F_SEAL_SHRINK) == 0 &&
        ftruncate(fd, 4096) == 0)
        return fd;
    close(fd);
    return -1;
}

static int roundtrip(size_t size, int vector)
{
    int pair[2], received;
    unsigned char data[4096], result[4096];
    for (size_t i = 0; i < size; i++)
        data[i] = (i * 73 + size) & 255;
    CHECK(socketpair(AF_UNIX, SOCK_STREAM, 0, pair) == 0);
    int fd = backing();
    CHECK(fd >= 0);
    unsigned char *source = mmap(NULL, 4096, PROT_READ | PROT_WRITE, MAP_SHARED, fd, 0);
    CHECK(source != MAP_FAILED);
    source[17] = 0x5a;
    source[4095] = 0xc3;
    size_t first = vector ? 3 : size;
    struct iovec iov[] = {{data, first}, {data + first, size - first}};
    ssize_t sent = transmit(pair[0], iov, 1 + vector, &fd);
    int error = sent < 0 ? errno : 0;
    printf("[RIGHTS-TEST] size=%zu vectors=%d sent=%zd errno=%d\n",
           size, 1 + vector, sent, error);
    if (sent != (ssize_t)size) {
        close(fd);
        munmap(source, 4096);
        close(pair[0]);
        close(pair[1]);
        return 1;
    }
    CHECK(close(fd) == 0);
    CHECK(close(pair[0]) == 0);
    size_t limit = vector ? 19 : 1;
    struct iovec out[] = {{result, 1}, {result + 1, limit - 1}};
    CHECK(receive(pair[1], out, 1 + vector, &received, MSG_CMSG_CLOEXEC) == (ssize_t)limit);
    CHECK(received >= 0 && fcntl(received, F_GETFD) == FD_CLOEXEC);
    CHECK(fcntl(received, F_GET_SEALS) == (F_SEAL_SHRINK | F_SEAL_SEAL));
    unsigned char *view = mmap(NULL, 4096, PROT_READ, MAP_SHARED, received, 0);
    CHECK(view != MAP_FAILED && view[17] == 0x5a && view[4095] == 0xc3);
    source[17] = 0x96;
    CHECK(close(received) == 0 && munmap(source, 4096) == 0 && view[17] == 0x96);
    CHECK(munmap(view, 4096) == 0);
    for (size_t done = limit; done < size;) {
        struct iovec rest = {result + done, size - done};
        ssize_t count = receive(pair[1], &rest, 1, &received, MSG_DONTWAIT);
        CHECK(count > 0 && received == -1);
        done += count;
    }
    CHECK(memcmp(result, data, size) == 0 && read(pair[1], result, 1) == 0);
    CHECK(close(pair[1]) == 0);
    return 0;
}

static int consecutive(void)
{
    int pair[2], received;
    CHECK(socketpair(AF_UNIX, SOCK_STREAM, 0, pair) == 0);
    int first = backing(), second = backing();
    CHECK(first >= 0 && second >= 0);
    CHECK(ftruncate(second, 8192) == 0);
    char original[] = "plain:one:two:tail";
    struct iovec before = {original, 6}, one = {original + 6, 4};
    struct iovec two = {original + 10, 4}, tail = {original + 14, 4};
    int invalid = -1;
    CHECK(transmit(pair[0], &one, 1, &invalid) == -1 && errno == EBADF);
    CHECK(transmit(pair[0], &before, 1, NULL) == 6);
    CHECK(transmit(pair[0], &one, 1, &first) == 4);
    CHECK(transmit(pair[0], &two, 1, &second) == 4);
    CHECK(transmit(pair[0], &tail, 1, NULL) == 4);
    CHECK(close(first) == 0 && close(second) == 0 && close(pair[0]) == 0);
    char output[sizeof(original) - 1];
    size_t received_count = 0, marked = 0;
    while (received_count < sizeof(output)) {
        struct iovec result = {output + received_count, sizeof(output) - received_count};
        ssize_t bytes = receive(pair[1], &result, 1, &received, 0);
        CHECK(bytes > 0);
        received_count += bytes;
        if (received >= 0) {
            size_t expected_end = marked == 0 ? 10 : 14;
            CHECK(marked < 2 && received_count == expected_end);
            CHECK(fcntl(received, F_GETFD) == 0);
            CHECK(fcntl(received, F_GET_SEALS) == (F_SEAL_SEAL | F_SEAL_SHRINK));
            CHECK(close(received) == 0);
            marked++;
        }
    }
    CHECK(marked == 2 && memcmp(output, original, sizeof(output)) == 0);
    CHECK(close(pair[1]) == 0);
    puts("[RIGHTS-TEST] mixed/consecutive and EBADF PASS");
    return 0;
}

static int backpressure(void)
{
    static unsigned char payload[1024 * 1024], output[4096];
    for (size_t offset = 0; offset < sizeof(payload); offset++)
        payload[offset] = (offset * 13 + offset / 31) & 255;
    int pair[2], received;
    CHECK(socketpair(AF_UNIX, SOCK_STREAM, 0, pair) == 0);
    int fd = backing();
    CHECK(fd >= 0);
    struct iovec iov = {payload, sizeof(payload)};
    ssize_t count = transmit(pair[0], &iov, 1, &fd);
    CHECK(count > 0 && (size_t)count < sizeof(payload));
    size_t queued = count;
    char sentinel = '@';
    struct iovec probe = {&sentinel, 1};
    CHECK(transmit(pair[0], &probe, 1, &fd) == -1 && errno == EAGAIN);
    size_t consumed = 0, marks = 0;
    while (consumed < queued) {
        struct iovec read_iov = {output, sizeof(output)};
        count = receive(pair[1], &read_iov, 1, &received, MSG_DONTWAIT);
        CHECK(count > 0 && memcmp(output, payload + consumed, count) == 0);
        if (received >= 0) {
            CHECK(consumed == 0 && close(received) == 0);
            marks++;
        }
        consumed += count;
    }
    CHECK(marks == 1);
    iov.iov_base = payload + queued;
    iov.iov_len = 31;
    CHECK(transmit(pair[0], &iov, 1, NULL) == 31);
    CHECK(transmit(pair[0], &probe, 1, &fd) == 1);
    struct iovec read_iov = {output, 31};
    CHECK(receive(pair[1], &read_iov, 1, &received, 0) == 31 && received == -1);
    CHECK(memcmp(output, payload + queued, 31) == 0);
    read_iov.iov_len = 1;
    CHECK(receive(pair[1], &read_iov, 1, &received, 0) == 1 && received >= 0);
    CHECK(output[0] == (unsigned char)sentinel && close(received) == 0);
    CHECK(transmit(pair[0], &probe, 1, &fd) == 1);
    CHECK(close(pair[1]) == 0);
    CHECK(transmit(pair[0], &probe, 1, &fd) == -1 && errno == EPIPE);
    CHECK(close(fd) == 0 && close(pair[0]) == 0);
    printf("[RIGHTS-TEST] short send=%zu full queue/retry and pending peer close PASS\n", queued);
    return 0;
}

int main(void)
{
    const size_t sizes[] = {15, 16, 17, 292, 4096};
    int failed = 0;
    for (size_t i = 0; i < sizeof(sizes) / sizeof(sizes[0]); i++)
        failed |= roundtrip(sizes[i], 0);
    failed |= roundtrip(292, 1);
    if (!failed) {
        failed |= consecutive();
        failed |= backpressure();
    }
    printf("[RIGHTS-TEST] %s\n", failed ? "FAIL" : "PASS");
    return failed;
}

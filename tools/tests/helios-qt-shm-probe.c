#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/socket.h>
#include <sys/syscall.h>
#include <unistd.h>

#define CHECK(expr) do { if (!(expr)) { printf("line %d: %s errno=%d\n", __LINE__, #expr, errno); return __LINE__; } } while (0)

int main(int argc, char **argv) {
    size_t size = argc == 2 ? strtoul(argv[1], NULL, 10) : 4173600;
    int fd = syscall(SYS_memfd_create, "wayland-shm", MFD_CLOEXEC | MFD_ALLOW_SEALING);
    CHECK(fd >= 0);
    CHECK(fcntl(fd, F_GETFD) == FD_CLOEXEC);
    CHECK(fcntl(fd, F_GET_SEALS) == 0);
    CHECK(fcntl(fd, F_ADD_SEALS, F_SEAL_SEAL | F_SEAL_SHRINK) == 0);
    CHECK(ftruncate(fd, size) == 0);
    unsigned char *pixels = mmap(NULL, size, PROT_READ | PROT_WRITE, MAP_SHARED, fd, 0);
    CHECK(pixels != MAP_FAILED);
    int copy = fcntl(fd, F_DUPFD_CLOEXEC, 0);
    CHECK(copy >= 0);
    CHECK(fcntl(copy, F_SETFD, FD_CLOEXEC) == 0);
    CHECK(close(fd) == 0);
    int pair[2];
    CHECK(socketpair(AF_UNIX, SOCK_STREAM, 0, pair) == 0);
    char byte = 'x';
    struct iovec io = { &byte, 1 };
    union { struct cmsghdr align; char bytes[CMSG_SPACE(sizeof(int))]; } ancillary = {0};
    struct msghdr msg = { .msg_iov = &io, .msg_iovlen = 1, .msg_control = ancillary.bytes,
                          .msg_controllen = sizeof(ancillary.bytes) };
    struct cmsghdr *control = CMSG_FIRSTHDR(&msg);
    control->cmsg_len = CMSG_LEN(sizeof(int));
    control->cmsg_level = SOL_SOCKET;
    control->cmsg_type = SCM_RIGHTS;
    memcpy(CMSG_DATA(control), &copy, sizeof(copy));
    CHECK(sendmsg(pair[0], &msg, MSG_DONTWAIT | MSG_NOSIGNAL) == 1);
    CHECK(close(copy) == 0);
    memset(&ancillary, 0, sizeof(ancillary));
    CHECK(recvmsg(pair[1], &msg, 0) == 1);
    control = CMSG_FIRSTHDR(&msg);
    CHECK(control && !(msg.msg_flags & MSG_CTRUNC) && control->cmsg_level == SOL_SOCKET &&
          control->cmsg_type == SCM_RIGHTS && control->cmsg_len == CMSG_LEN(sizeof(int)));
    memcpy(&fd, CMSG_DATA(control), sizeof(fd));
    CHECK(fcntl(fd, F_GET_SEALS) == (F_SEAL_SEAL | F_SEAL_SHRINK));
    CHECK(ftruncate(fd, size - 1) == -1 && errno == EPERM);
    CHECK(fcntl(fd, F_ADD_SEALS, F_SEAL_SHRINK) == -1 && errno == EPERM);
    unsigned char *reader = mmap(NULL, size, PROT_READ, MAP_SHARED, fd, 0);
    CHECK(reader != MAP_FAILED);
    CHECK(close(fd) == 0);
    pixels[size - 1] = 0x7b;
    CHECK(reader[size - 1] == 0x7b);
    CHECK(munmap(pixels, size) == 0);
    CHECK(reader[size - 1] == 0x7b);
    CHECK(munmap(reader, size) == 0);
    CHECK(close(pair[0]) == 0 && close(pair[1]) == 0);
    puts("Qt SHM probe passed");
    return 0;
}

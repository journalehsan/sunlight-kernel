#include <QCoreApplication>
#include <QFile>
#include <QJsonObject>
#include <QPluginLoader>
#include <cstdio>
#include <cerrno>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <unistd.h>

int main(int argc, char **argv)
{
    QCoreApplication app(argc, argv);
    if (argc != 2)
        return 2;
    QFile file(QString::fromLocal8Bit(argv[1]));
    if (!file.open(QIODevice::ReadOnly))
        return 3;
    struct stat record{};
    const char empty[] = "";
    errno = 0;
    const auto status = syscall(SYS_newfstatat, file.handle(), empty, &record, 0x1800);
    std::printf("newfstatat(%d,%p,%p,0x1800)=%ld errno=%d size=%lld\n",
                file.handle(), static_cast<const void *>(empty), static_cast<void *>(&record),
                status, errno, static_cast<long long>(record.st_size));
    const auto size = file.size();
    const auto data = file.map(0, size);
    std::printf("fd=%d size=%lld map=%s error=%s\n", file.handle(),
                static_cast<long long>(size), data ? "ok" : "failed",
                qPrintable(file.errorString()));
    if (data && !file.unmap(data))
        return 4;
    QPluginLoader plugin(QString::fromLocal8Bit(argv[1]));
    const auto metadata = plugin.metaData();
    std::printf("plugin metadata: %s; %s\n", metadata.isEmpty() ? "empty" : "present",
                qPrintable(plugin.errorString()));
    return metadata.isEmpty();
}

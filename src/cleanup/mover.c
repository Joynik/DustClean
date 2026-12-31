// Single-client macOS helper. The only mutation is a reversible, exclusive
// rename between a verified parent and the caller's empty staging directory.
#include <sys/socket.h>
#include <sys/un.h>
#include <sys/stat.h>
#include <sys/types.h>
#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <limits.h>
#include <signal.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

static int receive(int fd, void *dst, size_t len) {
    return recv(fd, dst, len, MSG_WAITALL) == (ssize_t)len;
}
static int reply(int fd, int32_t code) {
    return send(fd, &code, sizeof code, 0) == sizeof code;
}
static int read_text(int fd, char *dst, size_t capacity) {
    uint32_t n;
    if (!receive(fd, &n, sizeof n) || !n || n >= capacity ||
        !receive(fd, dst, n) || memchr(dst, 0, n)) return 0;
    dst[n] = 0;
    return 1;
}
static int empty(int dir) {
    int copy = openat(dir, ".", O_DIRECTORY | O_RDONLY | O_CLOEXEC);
    if (copy < 0) return 0;
    DIR *stream = fdopendir(copy);
    if (!stream) { close(copy); return 0; }
    int ok = 1;
    struct dirent *item;
    errno = 0;
    while ((item = readdir(stream))) {
        if (strcmp(item->d_name, ".") && strcmp(item->d_name, "..")) { ok = 0; break; }
    }
    if (errno) ok = 0;
    closedir(stream);
    return ok;
}

static int transfer(int fd, uid_t uid, int parent, int stage, const char *name,
                    const uint64_t expected[4]) {
    struct stat p, s, item;
    if (parent < 0 || stage < 0 || fstat(parent, &p) || fstat(stage, &s) ||
        (uint64_t)p.st_dev != expected[0] || p.st_ino != expected[1] ||
        s.st_dev != p.st_dev || s.st_ino != expected[2] || s.st_uid != uid ||
        (s.st_mode & 077) || !empty(stage) ||
        fstatat(parent, name, &item, AT_SYMLINK_NOFOLLOW) ||
        item.st_dev != p.st_dev || item.st_ino != expected[3] ||
        !(S_ISDIR(item.st_mode) || S_ISREG(item.st_mode) || S_ISLNK(item.st_mode)))
        return reply(fd, ESTALE);
    if (S_ISDIR(item.st_mode)) {
        int dir = openat(parent, name, O_RDONLY | O_DIRECTORY | O_NOFOLLOW);
        if (dir < 0) return reply(fd, errno);
        int ok = empty(dir);
        close(dir);
        if (!ok) return reply(fd, ENOTEMPTY);
    }
    if (renameatx_np(parent, name, stage, name, RENAME_EXCL)) return reply(fd, errno);
    // The client rechecks the staged entry and performs Trash or unlink as the
    // original user. Restore on refusal or disconnect, never overwrite a name.
    struct stat moved;
    int same = !fstatat(stage, name, &moved, AT_SYMLINK_NOFOLLOW) &&
               moved.st_dev == item.st_dev && moved.st_ino == item.st_ino;
    unsigned char committed = 0;
    int connected = same && reply(fd, 0) && receive(fd, &committed, 1);
    if (connected && committed == 1) return reply(fd, 0);
    if (fstatat(stage, name, &moved, AT_SYMLINK_NOFOLLOW) ||
        moved.st_dev != item.st_dev || moved.st_ino != item.st_ino)
        return reply(fd, ESTALE);
    if (renameatx_np(stage, name, parent, name, RENAME_EXCL)) return reply(fd, errno);
    return connected && reply(fd, 0);
}

int main(int argc, char **argv) {
    if (argc != 3) return 1;
    signal(SIGPIPE, SIG_IGN);
    struct sockaddr_un addr = { .sun_family = AF_UNIX, .sun_len = sizeof addr };
    if (strlcpy(addr.sun_path, argv[1], sizeof addr.sun_path) >= sizeof addr.sun_path) return 1;
    int fd = socket(AF_UNIX, SOCK_STREAM, 0);
    if (fd < 0 || connect(fd, (struct sockaddr *)&addr, sizeof addr)) return 1;
    uid_t uid;
    gid_t gid;
    pid_t pid;
    socklen_t len = sizeof pid;
    if (getpeereid(fd, &uid, &gid) || uid == 0 ||
        getsockopt(fd, SOL_LOCAL, LOCAL_PEERPID, &pid, &len) ||
        pid <= 0 || pid != strtol(argv[2], NULL, 10)) return 1;
    struct timeval limit = { .tv_sec = 300 };
    if (setsockopt(fd, SOL_SOCKET, SO_RCVTIMEO, &limit, sizeof limit)) return 1;
    if (!reply(fd, 0)) return 1;
    uint64_t ids[4];
    while (receive(fd, ids, sizeof ids)) {
        char base[PATH_MAX], staging[PATH_MAX], name[NAME_MAX+1];
        if (!read_text(fd, base, sizeof base) || !read_text(fd, staging, sizeof staging) ||
            !read_text(fd, name, sizeof name) || base[0] != '/' || staging[0] != '/' ||
            strchr(name, '/') || !strcmp(name, ".") || !strcmp(name, "..") ||
            !strrchr(staging, '/') || strncmp(strrchr(staging, '/') + 1, ".dustclean-stage-", 17))
            return 1;
        int flags = O_DIRECTORY | O_RDONLY | O_NOFOLLOW_ANY | O_CLOEXEC;
        int parent = open(base, flags);
        int stage = open(staging, flags);
        int ok = transfer(fd, uid, parent, stage, name, ids);
        if (parent >= 0) close(parent);
        if (stage >= 0) close(stage);
        if (!ok) return 1;
    }
    return 0;
}

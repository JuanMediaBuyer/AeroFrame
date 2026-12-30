// SPDX-License-Identifier: GPL-3.0-or-later
// The Neural Engine's side of AMD Redstone, seen from the game: a small program of its own (redstone-helper.mm) that runs the two networks. Original WinMac work.
//
// macOS gives the Neural Engine to nobody under Rosetta: there Core ML names it and calculates everything on the processor, 107 ms for a picture of the second network where a native
// program takes 4 (M5 Air, 30 December 2026). So a native program does it, for both runtimes alike. The numbers lie in four IOSurfaces that both sides see: nothing is copied and nothing is sent
// but "run the first", "run the second" and "done". It is started only when the option is chosen, and it ends by itself as soon as the game closes the line to it, whatever the reason.
#pragma once
#include <IOSurface/IOSurfaceRef.h>
#include <cerrno>
#include <csignal>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <fcntl.h>
#include <mutex>
#include <poll.h>
#include <pthread.h>
#include <spawn.h>
#include <string>
#include <sys/socket.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

namespace rsfar {

enum { SURFACES = 4, WORDS = 200 };
enum : uint32_t { SAYS = 0x52534e32 };           // both sides are built together; another number is another build
// The first answer has the surfaces, every later one says how a run went. Asked for with one byte: 0 or 1.
struct Answer { uint32_t says, good, ids[SURFACES], w[SURFACES], h[SURFACES]; char why[WORDS]; };

struct Surface { IOSurfaceRef surface = nullptr; unsigned w = 0, h = 0; };

class Far {
public:
    Surface surfaces[SURFACES];

    Far() = default;
    Far(const Far &) = delete;
    Far &operator=(const Far &) = delete;
    ~Far()
    {
        if (line >= 0) close(line);              // the program ends on this
        for (Surface &s : surfaces) if (s.surface) CFRelease(s.surface);
        if (child <= 0) return;
        // Nobody waits for it to go, and none is left behind.
        pthread_t th;
        if (!pthread_create(&th, nullptr, reap, (void *)(intptr_t)child)) pthread_detach(th);
    }

    // program: its whole path; folder: neural/WIDTHxHEIGHT in Redstone's folder. Up to a minute the first time after an update of macOS, which translates the models anew.
    bool open(const char *program, const char *folder, unsigned w, unsigned h, std::string &why)
    {
        if (!program || access(program, X_OK)) { why = std::string("its program is not there: ") + (program ? program : ""); return false; }
        int two[2];
        if (socketpair(AF_UNIX, SOCK_STREAM, 0, two)) { why = strerror(errno); return false; }
        const int yes = 1;
        setsockopt(two[0], SOL_SOCKET, SO_NOSIGPIPE, &yes, sizeof yes);
        fcntl(two[0], F_SETFD, FD_CLOEXEC);
        fcntl(two[1], F_SETFD, FD_CLOEXEC);
        const std::string size = std::to_string(w) + "x" + std::to_string(h);
        char *const args[] = { const_cast<char *>(program), const_cast<char *>(folder), const_cast<char *>(size.c_str()), nullptr };
        // Nothing of Wine's surroundings: only where its user's files are.
        std::string kept[3];
        char *names[4] = {};
        int n = 0;
        for (const char *name : { "HOME", "TMPDIR", "USER" })
            if (const char *v = getenv(name)) { kept[n] = std::string(name) + "=" + v; names[n] = kept[n].data(); n++; }
        posix_spawn_file_actions_t files;
        posix_spawnattr_t how;
        posix_spawn_file_actions_init(&files);
        posix_spawnattr_init(&how);
        posix_spawn_file_actions_adddup2(&files, two[1], 0);
        posix_spawn_file_actions_addopen(&files, 1, "/dev/null", O_WRONLY, 0);
        posix_spawn_file_actions_addopen(&files, 2, "/dev/null", O_WRONLY, 0);
        sigset_t none, all;
        sigemptyset(&none);
        sigfillset(&all);
        posix_spawnattr_setsigmask(&how, &none);
        posix_spawnattr_setsigdefault(&how, &all);
        posix_spawnattr_setflags(&how, POSIX_SPAWN_CLOEXEC_DEFAULT | POSIX_SPAWN_SETSIGMASK | POSIX_SPAWN_SETSIGDEF);
        const int bad = posix_spawn(&child, program, &files, &how, args, names);
        posix_spawnattr_destroy(&how);
        posix_spawn_file_actions_destroy(&files);
        close(two[1]);
        line = two[0];
        if (bad) { child = 0; why = std::string("its program did not start: ") + strerror(bad); return false; }
        Answer a;
        const int came = hear(a, 60000);
        if (came <= 0) { why = came ? "its program ended before it said anything" : "Core ML did not open the models within a minute"; return false; }
        if (!a.good) { why = a.why; return false; }
        for (int i = 0; i < SURFACES; i++) {
            surfaces[i] = { IOSurfaceLookup(a.ids[i]), a.w[i], a.h[i] };
            IOSurfaceRef s = surfaces[i].surface;
            if (!s || IOSurfaceGetWidth(s) != a.w[i] || IOSurfaceGetHeight(s) != a.h[i] || IOSurfaceGetPixelFormat(s) != 'L00h') { why = "its memory was not found"; return false; }
        }
        return true;
    }

    // One run, the first network or the second, and back when its numbers are there: 1. 0: not within `ms`, and what was asked comes to nothing. -1: it is over with the program.
    // One thread at a time.
    int run(int which, int ms, std::string &why)
    {
        Answer a;
        // An answer that came too late for its picture is taken first: until then the program may still write.
        while (owed) {
            const int came = hear(a, ms);
            if (came <= 0) { why = came ? "its program ended" : "the Neural Engine is still at an earlier picture"; return came; }
            owed--;
            if (!a.good) { why = a.why; return -1; }
        }
        const uint8_t asks = uint8_t(which);
        ssize_t sent;
        do sent = write(line, &asks, 1); while (sent < 0 && errno == EINTR);
        if (sent != 1) { why = "its program ended"; return -1; }
        owed++;
        const int came = hear(a, ms);
        if (came <= 0) { why = came ? "its program ended" : "the Neural Engine took too long"; return came; }
        owed--;
        if (!a.good) { why = a.why; return -1; }
        return 1;
    }

private:
    int line = -1, owed = 0;
    size_t got = 0;                              // of an answer that has come in part
    Answer part = {};
    pid_t child = 0;

    static void *reap(void *of)
    {
        const pid_t pid = pid_t((intptr_t)of);
        // It ends on the closed line; one that hangs in Core ML is ended.
        for (int i = 0; i < 100; i++) {
            const pid_t r = waitpid(pid, nullptr, WNOHANG);
            if (r == pid || (r < 0 && errno != EINTR)) return nullptr;
            usleep(50000);
        }
        kill(pid, SIGKILL);
        while (waitpid(pid, nullptr, 0) < 0 && errno == EINTR) {}
        return nullptr;
    }

    int hear(Answer &a, int ms)
    {
        const uint64_t end = clock_gettime_nsec_np(CLOCK_UPTIME_RAW) + uint64_t(ms) * 1000000;
        while (got < sizeof part) {
            const uint64_t now = clock_gettime_nsec_np(CLOCK_UPTIME_RAW);
            pollfd p = { line, POLLIN, 0 };
            const int ready = poll(&p, 1, now >= end ? 0 : int((end - now + 999999) / 1000000));
            if (ready < 0 && errno == EINTR) continue;
            if (ready < 0) return -1;
            if (!ready) return 0;
            const ssize_t n = read(line, reinterpret_cast<char *>(&part) + got, sizeof part - got);
            if (n < 0 && errno == EINTR) continue;
            if (n <= 0) return -1;
            got += size_t(n);
        }
        got = 0;
        a = part;
        a.why[WORDS - 1] = 0;
        return a.says == SAYS ? 1 : -1;
    }
};

} // namespace rsfar

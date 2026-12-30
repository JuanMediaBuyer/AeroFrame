// SPDX-License-Identifier: GPL-3.0-or-later
// Runs AMD Redstone's two networks on the Neural Engine for the game, as a native program of its own (redstone-far.h says why). Original WinMac work; the networks: redstone-neural.h.
//   winmac-neural FOLDER WIDTHxHEIGHT, with its line to the game as standard input. FOLDER is neural/WIDTHxHEIGHT in Redstone's folder.
// It says once where the memory lies, then runs what it is asked for, and ends when the line does.
#include "redstone-far.h"
#include "redstone-neural.h"
#include "redstone-deadline.h"

static bool say(const rsfar::Answer &a)
{
    const char *at = reinterpret_cast<const char *>(&a);
    for (size_t left = sizeof a; left;) {
        const ssize_t n = write(0, at, left);
        if (n < 0 && errno == EINTR) continue;
        if (n <= 0) return false;
        at += n;
        left -= size_t(n);
    }
    return true;
}

int main(int argc, char **argv)
{
    signal(SIGPIPE, SIG_IGN);
    (void)chdir("/");
    unsigned w = 0, h = 0;
    if (argc != 3 || sscanf(argv[2], "%ux%u", &w, &h) != 2 || !w || !h || w > 4096 || h > 4096) return 2;
    pthread_set_qos_class_self_np(QOS_CLASS_USER_INTERACTIVE, 0);
    rsneural::Networks all;
    rsfar::Answer a = {};
    a.says = rsfar::SAYS;
    std::string why;
    @autoreleasepool {
        NSString *folder = @(argv[1]);
        a.good = folder && rsneural::proven(folder, why) && all.open(folder, w, h, why);
        if (a.good) {
            rsneural::Field *const four[rsfar::SURFACES] = { &all.in(rsneural::Look), &all.way(), &all.in(rsneural::Blend), &all.out(rsneural::Blend) };
            for (int i = 0; i < rsfar::SURFACES; i++) {
                a.ids[i] = IOSurfaceGetID(four[i]->surface());
                a.w[i] = four[i]->shape.width;
                a.h[i] = four[i]->shape.channels * four[i]->shape.height;
            }
        }
    }
    snprintf(a.why, sizeof a.why, "%s", why.c_str());
    if (!say(a) || !a.good) return 1;
    rs_deadline(3, 10);
    for (;;) {
        uint8_t which = 0;
        const ssize_t n = read(0, &which, 1);
        if (n < 0 && errno == EINTR) continue;
        if (n <= 0) return 0;
        why.clear();
        rsfar::Answer b = {};
        b.says = rsfar::SAYS;
        @autoreleasepool { b.good = which ? all.second(why) : all.first(why); }
        snprintf(b.why, sizeof b.why, "%s", why.c_str());
        if (!say(b)) return 0;
    }
}

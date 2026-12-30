/* For a try: the clock that only goes forward, moved. `tools/server.py` puts this before a program. The file that
   NOVA_AHEAD names holds by how many nanoseconds it is ahead, and can change while the program runs. The system itself does
   not know of it, so moments that a program waits for are told to the system in its own time. */
#define _GNU_SOURCE
#include <dlfcn.h>
#include <fcntl.h>
#include <linux/futex.h>
#include <stdarg.h>
#include <stdint.h>
#include <stdlib.h>
#include <sys/mman.h>
#include <sys/syscall.h>
#include <time.h>
#include <unistd.h>

#define SECOND 1000000000LL

static const volatile int64_t none = 0;
static const volatile int64_t *ahead = &none;

__attribute__((constructor)) static void begins(void) {
    const char *name = getenv("NOVA_AHEAD");
    int file = name ? open(name, O_RDONLY | O_CLOEXEC) : -1;
    if (file < 0) return;
    void *at = mmap(NULL, sizeof *ahead, PROT_READ, MAP_SHARED, file, 0);
    if (at != MAP_FAILED) ahead = at;
    close(file);
}

static int goes_forward(clockid_t which) {
    return which == CLOCK_MONOTONIC || which == CLOCK_MONOTONIC_RAW || which == CLOCK_MONOTONIC_COARSE || which == CLOCK_BOOTTIME;
}

static struct timespec moved(struct timespec it, int64_t by) {
    int64_t all = it.tv_sec * SECOND + it.tv_nsec + by;
    if (all < 0) all = 0;
    return (struct timespec){.tv_sec = all / SECOND, .tv_nsec = all % SECOND};
}

int clock_gettime(clockid_t which, struct timespec *now) {
    static int (*real)(clockid_t, struct timespec *);
    if (!real) real = dlsym(RTLD_NEXT, "clock_gettime");
    int done = real(which, now);
    if (!done && goes_forward(which)) *now = moved(*now, *ahead);
    return done;
}

int clock_nanosleep(clockid_t which, int how, const struct timespec *until, struct timespec *left) {
    static int (*real)(clockid_t, int, const struct timespec *, struct timespec *);
    if (!real) real = dlsym(RTLD_NEXT, "clock_nanosleep");
    struct timespec own;
    if ((how & TIMER_ABSTIME) && goes_forward(which)) {
        own = moved(*until, -*ahead);
        until = &own;
    }
    return real(which, how, until, left);
}

/* Rust waits for a lock or a word of another thread with this, until a moment and not for so long. */
long syscall(long which, ...) {
    static long (*real)(long, ...);
    if (!real) real = dlsym(RTLD_NEXT, "syscall");
    long it[6];
    va_list all;
    va_start(all, which);
    for (int n = 0; n < 6; n++) it[n] = va_arg(all, long);
    va_end(all);
    struct timespec own;
    if (which == SYS_futex && (it[1] & FUTEX_CMD_MASK) == FUTEX_WAIT_BITSET && !(it[1] & FUTEX_CLOCK_REALTIME) && it[3]) {
        own = moved(*(const struct timespec *)it[3], -*ahead);
        it[3] = (long)&own;
    }
    return real(which, it[0], it[1], it[2], it[3], it[4], it[5]);
}

// Goes into a Nova that a walk started, beside unseen.m, and into no other program. While the file named in NOVA_LINE is
// there, this Nova and its engine have no line to the outside: what they send is lost without a word, nothing comes, and a
// connection that is used breaks. This computer itself (127.0.0.1) stays there.
// When the file <NOVA_LINE>.words comes, each program says in <NOVA_LINE>.has.<its number> which of the words in it lie
// anywhere in its memory. Each letter of the words is one higher there, so that this search does not find itself.
//
//   clang -dynamiclib line.c -o line.dylib
#include <arpa/inet.h>
#include <errno.h>
#include <mach/mach.h>
#include <mach/mach_vm.h>
#include <netinet/in.h>
#include <pthread.h>
#include <stdbool.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/uio.h>
#include <unistd.h>

struct msghdr_x { struct msghdr head; size_t len; };
extern ssize_t sendmsg_x(int, const struct msghdr_x *, u_int, int);
extern ssize_t recvmsg_x(int, struct msghdr_x *, u_int, int);

static const char *cut;

static char words[4096], piece[1 << 20];

static const char *lies(const char *word, size_t n, size_t much) {
    for (const char *at = piece, *end = piece + much - n; at <= end; at++) {
        if (!(at = memchr(at, word[0] - 1, end - at + 1))) return NULL;
        size_t i = 1;
        while (i < n && at[i] == word[i] - 1) i++;
        if (i == n) return at;
    }
    return NULL;
}

static void searches(FILE *says) {
    char *all[64]; int had[64] = {0}, count = 0;
    for (char *word = strtok(words, "\n"); word && count < 64; word = strtok(NULL, "\n")) all[count++] = word;
    mach_vm_address_t at = 0; mach_vm_size_t size = 0, read = 0; natural_t deep = 0;
    for (;; at += size) {
        struct vm_region_submap_info_64 is; mach_msg_type_number_t n = VM_REGION_SUBMAP_INFO_COUNT_64;
        if (mach_vm_region_recurse(mach_task_self(), &at, &size, &deep, (void *)&is, &n)) break;
        if (is.is_submap) { deep++; size = 0; continue; }
        // Only what the program itself can write to, and not the memory of the graphics card.
        if (!(is.protection & VM_PROT_WRITE) || is.user_tag == VM_MEMORY_IOACCELERATOR || is.user_tag == VM_MEMORY_IOSURFACE || is.pages_resident + is.pages_swapped_out == 0) continue;
        for (mach_vm_size_t from = 0; from < size; from += sizeof piece - 256) {
            mach_vm_size_t much = size - from < sizeof piece ? size - from : sizeof piece, got = 0;
            if (mach_vm_read_overwrite(mach_task_self(), at + from, much, (mach_vm_address_t)piece, &got)) continue;
            read += got;
            for (int i = 0; i < count; i++) {
                const char *it = had[i] < 5 && got >= strlen(all[i]) ? lies(all[i], strlen(all[i]), got) : NULL;
                if (!it) continue;
                // And what stands around it, for whoever asks where it came from.
                had[i]++; fprintf(says, "%s\t", all[i]);
                for (const char *c = it - piece > 120 ? it - 120 : piece; c < it + 200 && c < piece + got; c++) fputc(*c >= 32 && *c < 127 ? *c : '.', says);
                fputc('\n', says);
            }
        }
    }
    fprintf(says, "%s %llu\n", getprogname(), read >> 20);
}

static void *waits(void *_) {
    char asks[1024], has[1024], done[1024];
    snprintf(asks, sizeof asks, "%s.words", cut); snprintf(has, sizeof has, "%s.new.%d", cut, getpid()); snprintf(done, sizeof done, "%s.has.%d", cut, getpid());
    for (;; usleep(200000)) {
        if (access(asks, F_OK) || !access(done, F_OK)) continue;
        FILE *file = fopen(asks, "r"), *says = fopen(has, "w");
        if (file && says) { words[fread(words, 1, sizeof words - 1, file)] = 0; searches(says); }
        if (file) fclose(file);
        if (says) fclose(says);
        rename(has, done);
    }
    return NULL;
}

__attribute__((constructor)) static void begin(void) {
    pthread_t one;
    if ((cut = getenv("NOVA_LINE"))) pthread_create(&one, NULL, waits, NULL);
}

static bool outside(const struct sockaddr *to) {
    if (to->sa_family == AF_INET) return ntohl(((const struct sockaddr_in *)to)->sin_addr.s_addr) >> 24 != 127;
    if (to->sa_family != AF_INET6) return false;
    const struct in6_addr *it = &((const struct sockaddr_in6 *)to)->sin6_addr;
    return !IN6_IS_ADDR_LOOPBACK(it) && !(IN6_IS_ADDR_V4MAPPED(it) && it->s6_addr[12] == 127);
}

// 0: it goes on. Else the kind of a socket that has no line now.
static int gone(int fd) {
    if (!cut || access(cut, F_OK)) return 0;
    int had = errno, kind = 0;
    struct sockaddr_storage at = {0};
    socklen_t long_ = sizeof at, size = sizeof kind;
    if (getsockopt(fd, SOL_SOCKET, SO_TYPE, &kind, &size) || getsockname(fd, (void *)&at, &long_)) kind = 0;
    else if (at.ss_family != AF_INET && at.ss_family != AF_INET6) kind = 0;
    // One of datagrams belongs to nobody here but the way between two engines.
    else if (kind == SOCK_STREAM) {
        long_ = sizeof at;
        if (getpeername(fd, (void *)&at, &long_) || !outside((void *)&at)) kind = 0;
        else shutdown(fd, SHUT_RDWR);
    }
    errno = had;
    return kind;
}

#define LOST(fd, all) if (gone(fd) == SOCK_DGRAM) return all
// What came meanwhile is read and thrown away.
#define NOTHING(fd, reads) if (gone(fd) == SOCK_DGRAM) { while ((reads) >= 0) {} return -1; }

static size_t all(const struct msghdr *it) { size_t n = 0; for (int i = 0; i < it->msg_iovlen; i++) n += it->msg_iov[i].iov_len; return n; }
static ssize_t send_(int fd, const void *it, size_t n, int how) { LOST(fd, n); return send(fd, it, n, how); }
static ssize_t sendto_(int fd, const void *it, size_t n, int how, const struct sockaddr *to, socklen_t l) { LOST(fd, n); return sendto(fd, it, n, how, to, l); }
static ssize_t sendmsg_(int fd, const struct msghdr *it, int how) { LOST(fd, all(it)); return sendmsg(fd, it, how); }
static ssize_t sendmsg_x_(int fd, const struct msghdr_x *it, u_int n, int how) { LOST(fd, n); return sendmsg_x(fd, it, n, how); }
static ssize_t writev_(int fd, const struct iovec *it, int n) { gone(fd); return writev(fd, it, n); }
static ssize_t recv_(int fd, void *it, size_t n, int how) { NOTHING(fd, recv(fd, it, n, how)); return recv(fd, it, n, how); }
static ssize_t recvfrom_(int fd, void *it, size_t n, int how, struct sockaddr *by, socklen_t *l) { NOTHING(fd, recvfrom(fd, it, n, how, by, l)); return recvfrom(fd, it, n, how, by, l); }
static ssize_t recvmsg_(int fd, struct msghdr *it, int how) { NOTHING(fd, recvmsg(fd, it, how)); return recvmsg(fd, it, how); }
static ssize_t recvmsg_x_(int fd, struct msghdr_x *it, u_int n, int how) { NOTHING(fd, recvmsg_x(fd, it, n, how)); return recvmsg_x(fd, it, n, how); }
static int connect_(int fd, const struct sockaddr *to, socklen_t l) {
    if (cut && !access(cut, F_OK) && outside(to)) { errno = ENETUNREACH; return -1; }
    return connect(fd, to, l);
}

__attribute__((used, section("__DATA,__interpose"))) static struct { const void *ours, *theirs; } swaps[] = {
    {send_, send}, {sendto_, sendto}, {sendmsg_, sendmsg}, {sendmsg_x_, sendmsg_x}, {writev_, writev},
    {recv_, recv}, {recvfrom_, recvfrom}, {recvmsg_, recvmsg}, {recvmsg_x_, recvmsg_x}, {connect_, connect},
};

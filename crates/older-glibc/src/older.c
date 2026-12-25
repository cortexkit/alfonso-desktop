/* A program needs the newest glibc version that any function it calls was
 * tagged with where it was built. Built on Ubuntu 24.04, seven functions alone
 * kept the app from starting on Ubuntu 22.04, Debian 12 and Red Hat 9:
 *
 * - strtol, strtoul and sscanf: glibc 2.38's headers send C code compiled
 *   with GNU extensions to __isoc23_ copies of them, which also read binary
 *   numbers such as 0b101. The C libraries inside the app were written before
 *   those existed and don't rely on that.
 * - hypot and hypotf: glibc 2.35 gave them a new version that no longer sets
 *   errno. Nothing here reads errno after them.
 *
 * - pidfd_getpid and pidfd_spawnp: Rust's standard library uses these glibc
 *   2.39 functions where they exist, and starts a program another way where
 *   they don't. GNU ld, which links the Arm build, records them as needed all
 *   the same.
 *
 * Defined in the program itself, they need nothing of the system but the
 * older functions they call. No header is included, because the headers are
 * what redirects the calls. */

typedef __builtin_va_list arguments;

long strtol(const char *text, char **end, int base);
unsigned long strtoul(const char *text, char **end, int base);
int __isoc99_vsscanf(const char *text, const char *format, arguments list);

long __isoc23_strtol(const char *text, char **end, int base) {
    return strtol(text, end, base);
}

unsigned long __isoc23_strtoul(const char *text, char **end, int base) {
    return strtoul(text, end, base);
}

int __isoc23_sscanf(const char *text, const char *format, ...) {
    arguments list;
    __builtin_va_start(list, format);
    int read = __isoc99_vsscanf(text, format, list);
    __builtin_va_end(list);
    return read;
}

/* The same functions under the names glibc once gave them for callers that
 * don't read errno, at the version that has them on each processor. Every
 * later glibc keeps them for old programs. Asking for the older `hypot` by
 * its version wouldn't do: the linker takes the one below for it, and the
 * function would call itself. */
#if defined(__x86_64__)
#define WITH_THEM "GLIBC_2.15"
#elif defined(__aarch64__)
#define WITH_THEM "GLIBC_2.17"
#else
#error "Name the glibc version that has __hypot_finite on this processor."
#endif

double older_hypot(double x, double y);
float older_hypotf(float x, float y);
__asm__(".symver older_hypot, __hypot_finite@" WITH_THEM);
__asm__(".symver older_hypotf, __hypotf_finite@" WITH_THEM);

double hypot(double x, double y) { return older_hypot(x, y); }
float hypotf(float x, float y) { return older_hypotf(x, y); }

/* "Function not implemented", the same number on every Linux processor this
 * is built for. */
#define NOT_THERE 38

int *__errno_location(void);

/* The standard library takes this answer from either as "not on this system",
 * and starts the program the other way. */
int pidfd_getpid(int pidfd) {
    (void)pidfd;
    *__errno_location() = NOT_THERE;
    return -1;
}

int pidfd_spawnp(int *pidfd, const char *file, const void *actions,
                 const void *attributes, char *const arguments[],
                 char *const environment[]) {
    (void)pidfd, (void)file, (void)actions, (void)attributes;
    (void)arguments, (void)environment;
    return NOT_THERE;
}

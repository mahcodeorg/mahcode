/* Linked into the Linux app by scripts/rune-app-build.sh with --wrap.
 *
 * glibc 2.35 gave hypot and hypotf new symbol versions. Built on a newer system the app would
 * need 2.35 for these two functions alone, while the packages promise 2.34. This binds the
 * versions that every glibc has. */
#if defined(__x86_64__)
#define OLD_GLIBC "GLIBC_2.2.5"
#elif defined(__aarch64__)
#define OLD_GLIBC "GLIBC_2.17"
#else
#error "add the oldest glibc symbol version of this architecture"
#endif

extern double old_hypot(double, double);
extern float old_hypotf(float, float);
__asm__(".symver old_hypot, hypot@" OLD_GLIBC);
__asm__(".symver old_hypotf, hypotf@" OLD_GLIBC);

double __wrap_hypot(double x, double y) { return old_hypot(x, y); }
float __wrap_hypotf(float x, float y) { return old_hypotf(x, y); }

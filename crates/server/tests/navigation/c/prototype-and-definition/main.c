// entry: c.def.prototype-and-definition-listed
//
// A prototype and the definition in the same file declare one function, so
// a call jumps to the definition. So does the prototype's own name.
int helper(void);
//  ^ def proto
//  ^ jump body

static int twice(int n);
//         ^ jump twice
//         ^ def twice-proto

int main(void) { return helper() + twice(2); }
//                      ^ jump body
//                                 ^ jump twice

int helper(void) { return 1; }
//  ^ def body
//  ^ jump body

static int twice(int n) { return n * 2; }
//         ^ def twice
//         ^ jump twice

// Control: a definition in each #ifdef branch is still a list.
int pick(void);
//  ^ def pick-proto
#ifdef FAST
int pick(void) { return 1; }
//  ^ def pick-fast
#else
int pick(void) { return 2; }
//  ^ def pick-slow
#endif

int choose(void) { return pick(); }
//                        ^ list pick-fast, pick-slow

// Control: a function-like macro of the same name, under a condition that is
// not evaluated, can replace the call, so it stays a list.
static void check(int);
//          ^ def check-proto
static void check(int x) { (void)x; }
//          ^ def check-body
#ifdef NDEBUG
#define check(x)
//      ^ def check-macro
#endif

void verify(void) { check(1); }
//                  ^ list check-body, check-macro

// Control: a prototype in one `#if` arm and a stub in the other are never
// compiled together; the prototype's definition is in another file (Git's
// gettext.h), so a call stays a list.
#ifndef NO_GETTEXT
void setup_gettext(void);
//   ^ def gettext-proto
#else
static inline void setup_gettext(void) {}
//                 ^ def gettext-stub
#endif

void start(void) { setup_gettext(); }
//                 ^ list gettext-proto, gettext-stub

// A prototype and its definition in the same arm still jump.
#ifdef _WIN32
#else
static int unix_open(void);
//         ^ jump unix-open
static int unix_open(void) { return 0; }
//         ^ def unix-open
#endif

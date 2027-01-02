// entry: c.def.enum-constants
//
// An enum constant declared in a function is named from its declaration to
// the end of the block. Before it, or in the other arm of an #if, a use
// means what it meant without the enum.
int lim = 5;
//  ^ def global-lim
int mode = 0;
//  ^ def global-mode

int f(int arg) {
//        ^ def param-arg
    int y = lim + arg;
    //      ^ jump global-lim
    //            ^ jump param-arg
    enum { lim = 1, arg = 2 };
    //     ^ def enum-lim
    //              ^ def enum-arg
    return y + lim + arg;
    //         ^ jump enum-lim
    //               ^ jump enum-arg
}

int g(void) {
#ifdef FIXED
    enum { mode = 1 };
    //     ^ def enum-mode
    return mode;
#else
    return mode;
    //     ^ jump global-mode
#endif
}

#if !JOBS
enum { doing_jobctl = 0 };
//     ^ def enum-jobctl
#else
static int doing_jobctl;
//         ^ def var-jobctl
//         ^ jump var-jobctl
#endif

static int tftp_protocol(
        IF_TFTP(, const char *remote_file)
        IF_FEATURE_TFTP_BLOCKSIZE(, int blksize))
{
#if !ENABLE_FEATURE_TFTP_BLOCKSIZE
    enum { blksize = 512 };
    //     ^ def enum-blksize
#endif
    return blksize;
    //     ^ list enum-blksize
}

#ifdef FAST
int h(void) {
    enum { step = 2 };
    //     ^ def enum-step
    return step;
    //     ^ jump enum-step
}
#else
int h(void) { return 1; }
#endif

// entry: c.def.callback-parameters-in-c
//
// An #ifdef inside an else-if chain breaks the parse, and error recovery
// reads `(fd == CWD || *path == '/')` as a parameter list. The `path` in it
// is a use of stat_path's own parameter, not a callback's.
int stat_path(int fd, const char *restrict path, int flag)
//                                         ^ def path
{
    int ret;
    if (flag == EMPTY_PATH && !*path) {
        ret = sys_fstat(fd);
    }
#ifdef HAVE_LSTAT
    else if ((fd == CWD || *path == '/') && flag == NOFOLLOW)
//                          ^ jump path; known failure: gets list path
        ret = sys_lstat(path);
#endif
    else ret = sys_fstatat(fd, path, flag);
    return ret;
}

// With its macros unexpanded, `THREAD_RET(STDCALL *func)(void *)` reads as a
// function returning a function. func is start_thread's own parameter.
int start_thread(THREAD_RET(STDCALL *func)(void *), void *arg)
//                                   ^ def func
{
    return create_thread(func, arg);
//                       ^ jump func
}

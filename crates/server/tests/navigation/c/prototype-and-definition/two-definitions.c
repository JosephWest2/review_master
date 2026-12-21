// entry: c.def.prototype-and-definition-listed
//
// Control: two definitions of one name in the same file, each under its own
// conditional with no other arm (Git's git-compat-util.h `skip_prefix`). A
// use cannot tell which is compiled, so it stays a list.
int skip(const char *s);
//  ^ def skip-proto
#ifdef FAST_SKIP
int skip(const char *s) { return s[0]; }
//  ^ def skip-fast
#endif
#ifndef FAST_SKIP
int skip(const char *s) { return s[1]; }
//  ^ def skip-slow
#endif

int strip(const char *s) { return skip(s); }
//                                ^ list skip-fast, skip-slow

// entry: c.def.prototype-and-definition-listed
//
// A prototype and its definition in the first arms of two conditionals with
// the same condition (OpenSSL's crypto/initthread.c). Declarations in
// different arms stay a list, and the first arm of an `#if` with an `#else`
// counts as an arm, although here both are compiled together.
#ifndef FIPS_MODULE
static void remove_handlers(void *arg);
//          ^ def remove-proto
#else
static int fips_ready;
#endif

void stop(void *arg) { remove_handlers(arg); }
//                     ^ jump remove-body; known failure: gets list remove-proto, remove-body

#ifndef FIPS_MODULE
static void remove_handlers(void *arg) { (void)arg; }
//          ^ def remove-body
#else
static int fips_done;
#endif

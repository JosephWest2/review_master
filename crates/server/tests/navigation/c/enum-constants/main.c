// entry: c.def.enum-constants
#include "colors.h"

enum Shade { DARK, LIGHT = DARK + 1 };
//           ^ def dark
//                         ^ jump dark

int pick(enum Color c) {
    switch (c) {
    case RED:
    //   ^ jump red
        return DARK;
        //     ^ jump dark
    default:
        return MAX_ITEMS + GREEN;
        //     ^ jump max-items
        //                 ^ jump green
    }
}

enum { LIMIT = 4 };
//     ^ def limit

int limit(void) { return LIMIT; }
//                       ^ jump limit

// An enum inside a function declares its constants in that function.
int local(void) {
    enum { INNER = 1 };
    //     ^ def inner
    return INNER;
    //     ^ jump inner
}

// Control: two functions each with their own constant of one name.
int first(void) { enum { STEP = 1 }; return STEP; }
//                       ^ def first-step
//                                          ^ jump first-step
int second(void) { enum { STEP = 2 }; return STEP; }
//                        ^ def second-step
//                                           ^ jump second-step

// Control: a local of the same name hides the constant.
int hidden(void) {
    int DARK = 3;
    //  ^ def local-dark
    return DARK;
    //     ^ jump local-dark
}

// An enum in a function's return type belongs to the file (Git's ls-refs.c).
static enum { UNBORN_IGNORE, UNBORN_ALLOW } unborn_config(void) { return UNBORN_ALLOW; }
//            ^ def unborn-ignore
//                           ^ def unborn-allow
//                                                                       ^ jump unborn-allow

int advertise(void) { return unborn_config() == UNBORN_IGNORE; }
//                                              ^ jump unborn-ignore

// A macro of the same name replaces the constant (Git's http-push.c, and
// glibc's `#define SOCK_STREAM SOCK_STREAM`). The constant's own name is
// still its declaration.
enum Status { STATUS_OK = 1 };
//            ^ def status-enum
//            ^ jump status-enum
#define STATUS_OK 1
//      ^ def status-macro

int ok(void) { return STATUS_OK; }
//                    ^ jump status-macro

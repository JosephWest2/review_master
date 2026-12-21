// entry: c.def.enum-constants
#include "colors.h"

enum Shade { DARK, LIGHT = DARK + 1 };
//           ^ def dark
//                         ^ jump dark

int pick(enum Color c) {
    switch (c) {
    case RED:
    //   ^ jump red; known failure: gets list red, palette-red
        return DARK;
        //     ^ jump dark; known failure: gets list dark
    default:
        return MAX_ITEMS + GREEN;
        //     ^ jump max-items
        //                 ^ jump green; known failure: gets list green
    }
}

enum { LIMIT = 4 };
//     ^ def limit

int limit(void) { return LIMIT; }
//                       ^ jump limit; known failure: gets list limit

// An enum inside a function declares its constants in that function.
int local(void) {
    enum { INNER = 1 };
    //     ^ def inner
    return INNER;
    //     ^ jump inner; known failure: gets list inner
}

// Control: a local of the same name hides the constant.
int hidden(void) {
    int DARK = 3;
    //  ^ def local-dark
    return DARK;
    //     ^ jump local-dark
}

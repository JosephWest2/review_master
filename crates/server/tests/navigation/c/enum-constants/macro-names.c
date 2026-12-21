// entry: c.def.enum-constants
//
// Control: the name a #define declares is the macro's own, never a use of an
// enum constant of that name.
#ifndef XML_STATUS_OK
//      ^ jump xml-macro
enum XML_Status { XML_STATUS_OK = 1 };
#define XML_STATUS_OK 1
//      ^ def xml-macro
//      ^ jump xml-macro
#endif

enum expr_type { E_NONE, E_OR };
#define E_OR(dep1, dep2) (((dep1)>(dep2))?(dep1):(dep2))
//      ^ def or-macro
//      ^ jump or-macro

int ok(void) { return XML_STATUS_OK; }
//                    ^ jump xml-macro

// Before the macro is defined, the name is still the enum constant.
enum { max_lazy_match = 16, max_insert_length = max_lazy_match };
//     ^ def lazy-enum
//                                              ^ jump lazy-enum
#define max_lazy_match (G1.max_lazy_match)

// entry: c.def.typedef-other-tag-same-name
//
// A typedef named like a struct that it does not alias: a bare name is the
// typedef and `struct Name` the struct (8 times in system headers, from
// wolfSSL). They stay a list, never a jump to the wrong one.
typedef struct Impl Shape;
//                  ^ def shape-alias
struct Shape { int sides; };
//     ^ def shape

// Also a typedef to a pointer to the struct of its own name.
typedef struct Handle *Handle;
//                     ^ def handle-pointer
struct Handle { int fd; };
//     ^ def handle

// entry: cpp.def.template-type-parameters
//
// `template<class T>` declares a type parameter. Inside the template, T is
// that parameter, even when the file also declares a struct named T.
struct T {};
//     ^ def struct

template<class T> T max(T a, T b) {
//             ^ def type-param
//                ^ jump type-param; known failure: gets jump struct
//                      ^ jump type-param; known failure: gets jump struct
    return a < b ? b : a;
}

// Control: outside the template, T is the struct.
struct Holder { T item; };
//              ^ jump struct

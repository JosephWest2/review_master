// entry: java.def.generic-type-parameters
//
// `class Box<T>` declares a type parameter. Inside Box, T is that parameter,
// even when the package also has a class named T.
package app;

class Box<T> {
    //    ^ def type-param
    T value;
//  ^ jump type-param; known failure: gets jump class
}

// Control: outside Box, T is the class.
class Holder {
    T item;
//  ^ jump class
}

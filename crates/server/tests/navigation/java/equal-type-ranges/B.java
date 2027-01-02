package p; class B extends A implements J { C c; }
//                                          ^ list i-c, j-c
interface J { class C {} }
//                  ^ def j-c
// entry: java.imp.nested-and-qualified-types

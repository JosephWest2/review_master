// entry: cpp.def.constrained-template-parameters
//
// The grammar reads a constrained type parameter (`template <C T>`) as a value
// parameter. Inside the template, T is still the parameter, even where it is
// used as a type and a struct T exists outside.
struct T {};
//     ^ def struct
template <class X> concept C = true;
namespace std { template <class X> concept integral = true; }
namespace ns { template <class X, class Y> concept C = true; }

template <C T> void f(T t) {}
//          ^ def param
//                    ^ jump param

template <std::integral T> void g(T t) {}
//                      ^ def integral-param
//                                ^ jump integral-param

template <ns::C<int> T> void h(T t) {}
//                   ^ def ns-param
//                             ^ jump ns-param

template <C... T> void each(T... t) {}
//             ^ def pack
//                          ^ jump pack

template <C T = int> void with_default(T t) {}
//          ^ def default-param
//                                     ^ jump default-param

template <C T> struct Box { T value; T get(); };
//          ^ def box-param
//                          ^ jump box-param
template <C T> T Box<T>::get() { return value; }
//          ^ def get-param
//             ^ jump get-param
//                   ^ jump get-param

// A value parameter answers as before, whatever its type.
struct MyStruct { int v; };
enum Enum { A };
template <int N> int size() { return N; }
//            ^ def n
//                                   ^ jump n
template <MyStruct S> int value() { return S.v; }
//                 ^ def s
//                                         ^ jump s
template <Enum E> int first() { return E; }
//             ^ def e
//                                     ^ jump e

// A qualified name is never the template parameter, as in `qn::N<1>`.
namespace qn { template <int> struct N {}; template <class> struct T {}; }
//                                   ^ def qn-n
//                                                                 ^ def qn-t
struct Holder { int N; };
//                  ^ def holder-n
template <int N> struct Q {
//            ^ def q-n
  qn::N<1> a;
//    ^ list qn-n
  ::qn::N<N> b;
//      ^ list qn-n
//        ^ jump q-n
  typename qn::template N<1> c;
//                      ^ list qn-n
  void f(qn::N<N>);
//           ^ list qn-n
  using X = qn::N<N>;
//              ^ list qn-n
  int d = sizeof(qn::N);
//                   ^ list qn-n
  int e(Holder h) { return h.N; }
//                           ^ list holder-n, qn-n
};
template <C T> struct QT { qn::T<int> a; };
//                             ^ jump qn-t; known failure: gets jump struct
template <class T> struct QU { qn::T<int> a; };
//                                 ^ jump qn-t; known failure: gets jump struct

// Control: outside the templates, T is the struct.
void outside(T t) {}
//           ^ jump struct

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
namespace qn {
template <int> struct N { static const int value = 1; using type = int; template <int> struct X {}; };
//                    ^ def qn-n
template <class> struct U { static const int value = 1; using type = int; };
//                      ^ def qn-u
}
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
  // A qualified template name that is itself a qualifier.
  typename qn::N<1>::type g;
//             ^ list qn-n
  int h = qn::N<1>::value;
//            ^ list qn-n
  typename qn::N<1>::template X<2> i;
//             ^ list qn-n
  qn::N<1>::type j;
//    ^ list qn-n
  int k = sizeof(qn::N<1>::type);
//                   ^ list qn-n
  decltype(qn::N<1>::value) l;
//             ^ list qn-n
  typename ::qn::N<1>::type m;
//               ^ list qn-n
  typename qn:: template N<1> p;
//                       ^ list qn-n
  typename qn::
    template N<1>::type q;
//           ^ list qn-n
  // Control: with nothing in front, the name is the parameter.
  int n = N;
//        ^ jump q-n
  int o = N<1>::value;
//        ^ jump q-n
};
template <C U> struct QU { typename qn::U<int>::type a; int b = qn::U<int>::value; };
//                                      ^ list qn-u
//                                                                  ^ list qn-u
template <class U> struct QV { typename qn::U<int>::type a; int b = qn::U<int>::value; };
//                                          ^ list qn-u
//                                                                      ^ list qn-u
// Control: a bare qualifier is the parameter.
template <class P> struct QP { typename P::type a; typename P::template rebind<int> b; };
//              ^ def qp
//                                      ^ jump qp
//                                                          ^ jump qp

// Control: outside the templates, T is the struct.
void outside(T t) {}
//           ^ jump struct

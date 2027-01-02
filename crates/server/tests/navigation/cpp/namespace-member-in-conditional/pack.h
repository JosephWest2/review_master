// entry: cpp.def.namespace-members
// Boost.Intrusive's pack_options.hpp has this shape: the `#else` branch
// declares its own `pack`, which the parser does not count, so the other
// branch's `pack` looks like the only one.
#ifndef PACK_H
#define PACK_H
namespace n {
#if !defined(VARIADIC)
template<class A, class B> struct pack { typedef A type; };
//                                ^ def pack
template<class A> struct same { typedef pack<A, A> type; };
//                                      ^ jump pack
#else
template<class... T> struct pack;
template<class A> struct pack<A> { typedef A type; };
//                       ^ list pack
template<class A, class... T> struct pack<A, T...> : pack<T...> {};
//                                                   ^ list pack
#endif
}
#endif

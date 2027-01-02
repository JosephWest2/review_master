// entry: cpp.def.namespace-members
// Each branch of an `#if`, at any depth, is compiled without the others.
// A use outside the conditional can mean the declaration in any branch.
namespace c {
#if defined(A)
int one();
//  ^ def one
#elif defined(B)
int two = one();
//        ^ list one
#else
#if defined(C)
int deep();
//  ^ def deep
int four = one();
//         ^ list one
#endif
int three = one();
//          ^ list one
#endif
#ifdef D
int dee();
//  ^ def dee
#else
int dee_use = dee();
//            ^ list dee
#endif
#ifndef E
int ee();
//  ^ def ee
int ee_use = ee();
//           ^ jump ee
#else
int ee_other = ee();
//             ^ list ee
#endif
#if defined(F)
int deep_use = deep();
//             ^ jump deep
#endif
}
int outside = c::one() + c::ee();
//               ^ jump one

// entry: cpp.def.namespace-members
// Another file's conditionals do not separate anything here, even where
// a position in chains.h falls inside this file's other branch.
#include "chains.h"
#if defined(G)
int g = c::deep();
//         ^ jump deep
#else
int other_branch_01;
int other_branch_02;
int other_branch_03;
int other_branch_04;
int other_branch_05;
int other_branch_06;
#endif

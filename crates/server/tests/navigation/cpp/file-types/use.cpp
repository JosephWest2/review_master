// entry: cpp.hl.unmapped-extensions
#include "w.tcc"
#include "w.inl"
#include "w.cppm"
int all() { return helper_tcc() + helper_inl() + helper_cppm(); }
//                 ^ jump tcc
//                                ^ jump inl
//                                               ^ jump cppm

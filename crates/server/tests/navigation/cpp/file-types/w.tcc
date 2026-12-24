// entry: cpp.hl.unmapped-extensions
int helper_tcc();
//  ^ def tcc
int run_tcc() { return helper_tcc(); }
//                     ^ jump tcc

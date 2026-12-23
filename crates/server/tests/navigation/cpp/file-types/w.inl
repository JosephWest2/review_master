// entry: cpp.hl.unmapped-extensions
int helper_inl();
//  ^ def inl
int run_inl() { return helper_inl(); }
//                     ^ jump inl

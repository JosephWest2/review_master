// entry: cpp.hl.unmapped-extensions
int import;
//  ^ def import-var
int module;
//  ^ def module-var
int read() { return import + module; }
//                  ^ jump import-var
//                           ^ jump module-var

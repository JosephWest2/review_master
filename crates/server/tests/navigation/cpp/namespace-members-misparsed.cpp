// entry: cpp.def.namespace-members
// A macro the parser cannot read breaks this file, so its qualifiers are
// not recorded, and a namespace member keeps its list.
namespace m { int only(); }
//                ^ def monly
MACRO(int) broken( {
int q() { return lib::m::only(); }
//                       ^ list monly

// entry: cpp.hl.unmapped-extensions
module;
//^ nothing
export module Parts;
import :part;
//^ nothing
//      ^ nothing
import <vector>;
//      ^ nothing
import "h.h";
//      ^ plain text
import std;
export int read(std::expected<int, int> e) { return *e; }
//              ^ nothing
module :private;
//^ nothing

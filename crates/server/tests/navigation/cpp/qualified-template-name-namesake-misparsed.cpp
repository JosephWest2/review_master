// entry: cpp.def.qualified-template-name-namesake
//
// Control, reduced from libstdc++'s `debug/formatter.h`: a declaration the
// parser misreads in a namespace names nothing new, so the use inside
// `__decltype` keeps the function outside.
  int
  __glibcxx_backtrace_full(
//^ def backtrace
    void*);
namespace std
{
    __decltype(&__glibcxx_backtrace_full)	_M_backtrace_full;
//              ^ jump backtrace
}

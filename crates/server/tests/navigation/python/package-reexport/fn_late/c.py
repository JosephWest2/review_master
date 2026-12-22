# entry: py.imp.package-reexport
#
# A module the package loads calls a function of another one it loaded
# earlier, and that function imports this module before `x` is bound.
from fn_late import x
#                   ^ jump fn_late/x.py; known failure: gets list fn-late-x, big-load-x, cls-load-x, deep-impl-x, dyn-load-x, early-x, fn-load-x, libpkg-x, loaded-impl-x, outer-x, self-load-x, star-load-x, starlate-impl-x, staronly-impl-x, sub-load-x, top-impl-x

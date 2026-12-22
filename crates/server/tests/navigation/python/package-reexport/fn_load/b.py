# entry: py.imp.package-reexport
#
# A function from another module, called before `x` is bound, imports this one.
from fn_load import x
#                   ^ jump fn_load/x.py; known failure: gets list fn-load-x, cls-load-x, deep-impl-x, dyn-load-x, early-x, libpkg-x, loaded-impl-x, outer-x, self-load-x, star-load-x, starlate-impl-x, staronly-impl-x, sub-load-x, top-impl-x

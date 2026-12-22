# entry: py.imp.package-reexport
#
# A module outside the package that x.py imports.
from self_load import x
#                     ^ jump self_load/x.py; known failure: gets list cls-load-x, deep-impl-x, dyn-load-x, early-x, fn-load-x, libpkg-x, loaded-impl-x, outer-x, self-load-x, star-load-x, starlate-impl-x, staronly-impl-x, sub-load-x, top-impl-x

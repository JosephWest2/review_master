# entry: py.imp.package-reexport
#
# The package loads this module by a computed name before it binds `x`.
from dyn2_load import x
#                     ^ jump dyn2_load/x.py; known failure: gets list dyn2-load-x, big-load-x, cls-load-x, deep-impl-x, dyn-load-x, early-x, fn-late-x, fn-load-x, libpkg-x, loaded-impl-x, outer-x, self-load-x, star-load-x, starlate-impl-x, staronly-impl-x, sub-load-x, top-impl-x

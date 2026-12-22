# entry: py.imp.package-reexport
#
# The package loads this module by `__import__` before it binds `x`.
from imp_load import x
#                    ^ jump imp_load/x.py; known failure: gets list imp-load-x, big-load-x, cls-load-x, deep-impl-x, dyn2-load-x, dyn-load-x, early-x, fn-late-x, fn-load-x, libpkg-x, loaded-impl-x, outer-x, self-load-x, star-load-x, starlate-impl-x, staronly-impl-x, sub-load-x, top-impl-x

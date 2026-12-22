# entry: py.imp.package-reexport
#
# `from .x import x` runs x.py, which loads this module before `x` is bound.
from self_load import x
#                     ^ jump self_load/x.py; known failure: gets list self-load-x, cls-load-x, deep-impl-x, dyn-load-x, early-x, fn-load-x, libpkg-x, loaded-impl-x, outer-x, star-load-x, starlate-impl-x, staronly-impl-x, sub-load-x, top-impl-x

# entry: py.imp.package-reexport
#
# A star import in the package loads this module before it binds `x`.
from star_load import x
#                     ^ jump star_load/x.py; known failure: gets list star-load-x, cls-load-x, deep-impl-x, dyn-load-x, early-x, fn-load-x, libpkg-x, loaded-impl-x, outer-x, self-load-x, starlate-impl-x, staronly-impl-x, sub-load-x, top-impl-x

__all__ = []

# entry: py.imp.package-reexport
#
# A class body in the package imports this module before it binds `x`.
from cls_load import x
#                    ^ jump cls_load/x.py; known failure: gets list cls-load-x, deep-impl-x, dyn-load-x, early-x, fn-load-x, libpkg-x, loaded-impl-x, outer-x, self-load-x, star-load-x, starlate-impl-x, staronly-impl-x, sub-load-x, top-impl-x

# entry: py.imp.package-reexport
#
import top.L.x
from top import L

L.x
# ^ jump top/L/x.py; known failure: gets list cls-load-x, deep-impl-x, dyn-load-x, early-x, fn-load-x, libpkg-x, loaded-impl-x, outer-x, self-load-x, star-load-x, starlate-impl-x, staronly-impl-x, sub-load-x, top-impl-x

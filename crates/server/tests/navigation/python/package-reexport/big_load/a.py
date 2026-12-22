# entry: py.imp.package-reexport
#
# big.py has an import too long to read, so the modules it loads are not known.
from big_load import x
#                    ^ jump big_load/x.py; known failure: gets list big-load-x, cls-load-x, deep-impl-x, dyn-load-x, early-x, fn-late-x, fn-load-x, libpkg-x, loaded-impl-x, outer-x, self-load-x, star-load-x, starlate-impl-x, staronly-impl-x, sub-load-x, top-impl-x

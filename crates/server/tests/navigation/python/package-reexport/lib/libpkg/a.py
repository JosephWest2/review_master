# entry: py.imp.package-reexport
#
# The package loads this module by an absolute name the index does not resolve.
from . import x
#             ^ jump lib/libpkg/x.py; known failure: gets list libpkg-x, cls-load-x, deep-impl-x, dyn-load-x, early-x, fn-load-x, loaded-impl-x, outer-x, self-load-x, star-load-x, starlate-impl-x, staronly-impl-x, sub-load-x, top-impl-x

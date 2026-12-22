# entry: py.imp.package-reexport
#
# The package loads this module by an absolute name the index does not resolve.
from . import x
#             ^ list libpkg-x, lib/libpkg/x.py

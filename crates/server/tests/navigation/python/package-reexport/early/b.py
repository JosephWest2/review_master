# entry: py.imp.package-reexport
#
# The package loads this module through another it imports before binding
# `x`.
from early import x
#                 ^ list early-x, early/x.py

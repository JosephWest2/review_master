# entry: py.imp.package-reexport
#
# The package loads this module through another it imports before binding
# `x`.
from early import x
#                 ^ jump early/x.py; known failure: gets list early-x, deep-impl-x, loaded-impl-x, starlate-impl-x, staronly-impl-x

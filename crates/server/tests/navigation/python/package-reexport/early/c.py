# entry: py.imp.package-reexport
#
# The package imports this module after binding `x`.
from early import x
#                 ^ list early-x, early/x.py


def bar():
    return 1

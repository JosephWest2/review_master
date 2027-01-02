# entry: py.imp.package-reexport
#
# The package imports this module before its star import binds `x`.
from staronly import x
#                    ^ list staronly-impl-x, staronly/x.py


def foo():
    return 1

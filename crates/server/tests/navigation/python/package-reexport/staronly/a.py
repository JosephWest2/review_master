# entry: py.imp.package-reexport
#
# The package imports this module before its star import binds `x`.
from staronly import x
#                    ^ jump staronly/x.py; known failure: gets list staronly-impl-x, deep-impl-x, early-x, loaded-impl-x, starlate-impl-x


def foo():
    return 1

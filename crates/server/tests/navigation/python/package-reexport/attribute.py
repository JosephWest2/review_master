# entry: py.imp.package-reexport
#
# Another module loads `top.L.x`, which sets the package's `x` to the module.
import first
from top import L


def f():
    return L.x
#            ^ list top-impl-x, top/L/x.py


L.impl
# ^ list top-impl, top/L/impl.py

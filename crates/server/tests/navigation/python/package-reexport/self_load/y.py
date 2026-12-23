# entry: py.imp.package-reexport
#
# `from .x import x` runs x.py, which loads this module before `x` is bound.
from self_load import x
#                     ^ list self-load-x, self_load/x.py

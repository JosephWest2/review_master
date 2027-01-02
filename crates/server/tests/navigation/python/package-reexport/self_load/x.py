# entry: py.imp.package-reexport
#
# The package's `from .x import x` runs this file, which imports the name
# from the package before it is bound.
from . import y
import self_load.z
import self_load_out


def x():
#   ^ def self-load-x
    return 1


from self_load import x as again
#                          ^ list self-load-x, self_load/x.py

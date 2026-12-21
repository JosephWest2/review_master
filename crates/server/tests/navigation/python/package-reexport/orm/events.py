# entry: py.imp.package-reexport
#
# The package imports this module before it rebinds `mapper`, so `mapper` is
# still the submodule here. A module inside the package can run while the
# package is importing, so its import is not followed.
from . import mapper as mapperlib

mapperlib
# ^ jump orm/mapper.py; known failure: gets nothing

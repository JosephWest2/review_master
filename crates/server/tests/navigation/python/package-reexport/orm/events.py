# entry: py.imp.package-reexport
#
# The package imports this module before it rebinds `mapper`, so `mapper` is
# still the submodule here.
from . import mapper as mapperlib

mapperlib
# ^ list mapper-fn, orm/mapper.py

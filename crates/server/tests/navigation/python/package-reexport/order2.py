# entry: py.imp.package-reexport
#
# Another module loads the submodule first.
import loadfirst
from loaded import x
#                  ^ list loaded-impl-x, loaded/x.py

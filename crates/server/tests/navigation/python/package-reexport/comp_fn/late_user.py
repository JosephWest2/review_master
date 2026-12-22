# entry: py.imp.package-reexport
#
# Only a function the package never calls at import time imports this module.
from comp_fn import x
#                   ^ jump comp-fn-x

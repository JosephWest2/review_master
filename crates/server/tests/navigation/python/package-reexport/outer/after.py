# entry: py.imp.package-reexport
#
# `outer` imports this module after `outer.p` has run, though a module that
# `outer.p` loads early imports `outer`, which is running already.
from outer.p import x
#                   ^ jump outer-x

y = 1

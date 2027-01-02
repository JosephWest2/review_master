# entry: py.imp.star-import-and-all
from bare.impl import *
from lazy import *
r = x
#   ^ list bare-x, lazy-x
from bare.impl import visible
r = visible
#   ^ jump visible

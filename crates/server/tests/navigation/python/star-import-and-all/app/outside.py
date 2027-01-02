# entry: py.imp.star-import-and-all
#
# A star import from outside the snapshot can bind any name, so a built-in
# gets no card.
from os.path import *

join("a", "b")
# ^ outside or nothing
len([])
# ^ nothing

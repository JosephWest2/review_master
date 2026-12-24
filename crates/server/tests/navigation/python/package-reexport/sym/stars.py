# entry: py.imp.package-reexport
#
# An earlier star import binds `simplify`, but the segments on the next line
# name the package and its module.
from .simplify import *
from .simplify.simplify import *
#     ^ jump sym/simplify/__init__.py; known failure: gets list simplify-function
#              ^ jump sym/simplify/simplify.py; known failure: gets list simplify-function

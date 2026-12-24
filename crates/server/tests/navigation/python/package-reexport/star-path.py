# entry: py.imp.package-reexport
#
# A segment of a module path on a star-import line names a module, as on any
# other import line, even where the file also imports the same spelling.
from sym.simplify import simplify
from sym.simplify import *
#        ^ jump sym/simplify/__init__.py; known failure: gets list simplify-function

from web.apps import apps
from web.apps import *
#         ^ jump web/apps/__init__.py; known failure: gets list apps-class

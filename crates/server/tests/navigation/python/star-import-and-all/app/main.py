# entry: py.imp.star-import-and-all
#
# A star import binds the names its module lists in `__all__`, or else the
# names it binds that do not start with `_`.
from .helpers import *
from .listed import *
from .fields import *
from .dynamic import *
# The module path names the module, never the function of that name the
# star import binds. Module paths on import lines are #432.
from .tools import *
#      ^ jump app/tools.py; known failure: gets list tools-function

helper()
# ^ jump helper
shown()
# ^ jump shown
added()
# ^ jump added
appended()
# ^ jump appended

# Without `__all__`, a name that starts with `_` is not imported.
_private()
# ^ nothing; known failure: gets list private-helper

# `fields/__init__.py` builds `__all__` from `base.py`'s, as
# `django/db/models/__init__.py` does.
CharField()
# ^ jump char-field
Extra()
# ^ jump extra

# A name `__all__` may drop under a condition: a list.
maybe()
# ^ list maybe

# Neither module binds `len`, so it keeps its built-in card.
len([])
# ^ outside


# A declaration after the star imports replaces their binding where it has run.
def later():
#   ^ def main-later
    return 1


later()
# ^ jump main-later


def use():
    return later()
    #      ^ jump main-later


# A function's own binding hides the star import's.
def local():
    helper = 1
#   ^ def local-helper
    return helper
    #      ^ jump local-helper

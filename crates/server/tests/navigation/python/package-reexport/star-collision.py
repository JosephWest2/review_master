# entry: py.imp.submodule-collision
#
# Loading a submodule can replace the binding a star import takes.
import loaded.x
from loaded import *
got = x
#     ^ list loaded-impl-x, loaded/x.py

import loaded as renamed
got = renamed.x
#             ^ list loaded-impl-x, loaded/x.py

from late import *
got = tool
#     ^ list impl-tool, late/tool.py

from early import x as chosen
#                 ^ list early-x, early/x.py

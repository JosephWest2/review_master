# entry: py.imp.package-reexport
from compat import Url, common
#                  ^ list old-url, other-url
r = Url
#   ^ list old-url, other-url
r = common
#   ^ jump common

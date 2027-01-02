# entry: py.imp.from-import-submodule
#
# A relative import names the module beside this file. near.py begins with
# a name, and the jump still lands on the file, not on that name.
from . import near
#             ^ jump pkg/near.py

print(near.ready())
#     ^ jump pkg/near.py
#          ^ jump near-ready

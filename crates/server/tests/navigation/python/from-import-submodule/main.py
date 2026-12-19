# entry: py.imp.from-import-submodule
#
# `from pkg import sub` imports the module pkg/sub.py, which is in this
# snapshot. The reader should get that module, or a list, not an answer
# that says it is outside this repository.
# Naming the file accepts only the module file itself, so a jump to f in
# it does not count.
from pkg import sub
#               ^ jump pkg/sub.py or list pkg/sub.py; known failure: gets outside
import pkg.sub

print(sub.f())
#     ^ jump pkg/sub.py or list pkg/sub.py; known failure: gets outside
#         ^ jump sub-f; known failure: gets list sub-f

# Control: the same module imported by its full name.
print(pkg.sub.f())
#             ^ jump sub-f

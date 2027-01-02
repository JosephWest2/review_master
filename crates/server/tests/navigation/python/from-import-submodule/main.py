# entry: py.imp.from-import-submodule
#
# `from pkg import sub` imports the module pkg/sub.py, which is in this
# snapshot. The reader should jump to that module file, not get an answer
# that says it is outside this repository.
# Naming the file accepts only the module file itself, so a jump to f in
# it does not count.
from pkg import sub
#               ^ jump pkg/sub.py
import pkg.sub

print(sub.f())
#     ^ jump pkg/sub.py
#         ^ jump sub-f

# Control: the same module imported by its full name.
print(pkg.sub.f())
#             ^ jump sub-f

# The package declares a class with its submodule's name.
from pkg import shadow
#               ^ list package-shadow, pkg/shadow.py

print(shadow.run())
#     ^ list package-shadow, pkg/shadow.py
#            ^ jump package-run; known failure: gets list package-run, module-run

# The package imports the function from the same-named submodule.
from rebind import tool
#                  ^ list rebind-tool, rebind/tool.py

# A star import binds helper in a package that has a submodule
# `helper` too, and whichever module loads it sets the name to the module.
from star import helper
#                ^ list star-helper, star/helper.py

# Two submodules bound to one name give a list of both files.
try:
    from pkg import fast as impl
except ImportError:
    from pkg import slow as impl

print(impl)
#     ^ list pkg/fast.py, pkg/slow.py

import pkg as package
package.shadow
#       ^ list package-shadow, pkg/shadow.py

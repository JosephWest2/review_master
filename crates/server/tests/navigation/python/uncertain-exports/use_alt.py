# entry: py.imp.package-reexport
import alt.sub as s
a = s.name
#     ^ outside

from alt.sub import name
a = name
#   ^ jump real-name

import ok.sub as t
a = t.name
#     ^ jump real-name

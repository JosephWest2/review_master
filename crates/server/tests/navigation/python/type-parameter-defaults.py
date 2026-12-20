# entry: py.def.type-parameter-defaults
#
# Defaults next to type parameters. The grammar does not read a PEP 696
# default (`[T = int2]`), so that list declares nothing and its names answer
# as if there were no list. A function parameter's default value is evaluated
# outside the type parameters, so `T` there is the class.
class T: pass
#     ^ def cls
class int2: pass
#     ^ def int2

class C1[T = int2]:
#        ^ def default-t
#            ^ jump int2
    def m(self, x: T) -> int2: ...
#                  ^ jump default-t; known failure: gets jump cls
#                        ^ jump int2

def first[T](x: T = T): return x
#         ^ def param
#               ^ jump param
#                   ^ jump cls; known failure: gets jump param

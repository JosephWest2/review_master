# entry: py.def.type-parameter-defaults
#
# Defaults next to type parameters. A PEP 696 default (`[T = int2]`) is
# evaluated in the enclosing scope, as is a function parameter's default.
class T: pass
#     ^ def cls
class int2: pass
#     ^ def int2

class C1[T = int2]:
#        ^ def default-t
#            ^ jump int2
    def m(self, x: T) -> int2: ...
#                  ^ jump default-t
#                        ^ jump int2

class C2[S, T: int2 = int2, *Ts = int2, **P = int2]:
#        ^ def c2-s
#           ^ def c2-t
#              ^ jump int2
#                     ^ jump int2
#                            ^ def c2-ts
#                                 ^ jump int2
#                                         ^ def c2-p
#                                             ^ jump int2
    def m(self, x: T, *a: *Ts, **k: P.kwargs) -> S: ...
#                  ^ jump c2-t
#                          ^ jump c2-ts
#                                   ^ jump c2-p
#                                                ^ jump c2-s

def first[T](x: T = T): return x
#         ^ def param
#               ^ jump param
#                   ^ jump cls

# After `global`, the body names the module's binding, not the type parameter.
class ClassB[T]:
#            ^ def classb-t
    global T
    x: T
#      ^ jump cls

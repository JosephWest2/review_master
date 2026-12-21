# entry: py.def.type-parameters
#
# PEP 695 `[T]` declares a type parameter. Inside the function, class or type
# alias, T is that parameter, even when the module also has a class named T.
from typing import Callable

class T: pass
#     ^ def cls
def first[T](xs: list[T]) -> T: return xs[0]
#         ^ def param
#                     ^ jump param
#                            ^ jump param

class Box[T: int]:
#         ^ def class-param
    item: T
#         ^ jump class-param

type Pair[T] = tuple[T, T]
#         ^ def alias-param
#                    ^ jump alias-param

def call[*Ts, **P](f: Callable[P, tuple[*Ts]]) -> tuple[*Ts]: ...
#         ^ def ts
#               ^ def p
#                              ^ jump p
#                                        ^ jump ts
#                                                        ^ jump ts

# The declaration's own name is not a use of a parameter of that name.
def Pair2[Pair2](x: Pair2) -> Pair2: return x
#   ^ def pair2-func
#   ^ jump pair2-func
#         ^ def pair2-param
#                   ^ jump pair2-param

# Control: outside the declaration, T is the class.
def last(xs: list[T]) -> T: return xs[-1]
#                 ^ jump cls
#                        ^ jump cls

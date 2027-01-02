def x(): pass
#   ^ def bare-x

def visible(): pass
#   ^ def visible

class Proxy:
    def __getattr__(self, key): pass

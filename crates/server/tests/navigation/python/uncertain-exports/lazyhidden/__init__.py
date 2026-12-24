__all__ = ["x"]

def __getattr__(name):
    if name == "x":
        from .impl import x
        return x
    raise AttributeError(name)

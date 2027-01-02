import os

__all__ = ["maybe"]
if os.environ.get("NONE"):
    __all__ = []


def maybe():
#   ^ def maybe
    return 1

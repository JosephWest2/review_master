def _optional():
    return __import__("json")


def _later():
    from . import late_user


def _unused():
    _later()


_optional()
from .x import x

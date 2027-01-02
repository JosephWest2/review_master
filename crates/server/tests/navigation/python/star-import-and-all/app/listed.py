__all__ = ["shown"]
__all__ += ["added"]
__all__.append("appended")


def shown():
#   ^ def shown
    return 1


def helper():
#   ^ def listed-helper
    return 2


def added():
#   ^ def added
    return 3


def appended():
#   ^ def appended
    return 4

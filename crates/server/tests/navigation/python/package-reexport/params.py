# entry: py.imp.package-reexport
#
# A parameter named like a member of its class and like a name the package
# re-exports is its own declaration, and the body's uses are the parameter.
# A default value runs in the class body, so it names what the class body
# has bound by then.
from shop import Model


class Before:
    def Model(self):
    #   ^ def before-member
        return 1

    def build(self, Model, other=Model):
    #               ^ def before-param
    #               ^ jump before-param
    #                            ^ jump before-member
        def inner():
            return Model
            #      ^ jump before-param

        return Model
        #      ^ jump before-param


class After:
    @classmethod
    def build(cls, Model, other=Model):
    #              ^ def after-param
    #              ^ jump after-param
    #                           ^ jump model
        def inner():
            return Model
            #      ^ jump after-param

        return Model
        #      ^ jump after-param

    def Model(self):
        return 1

<?php
namespace Other;

class User {}
//    ^ def other-user

function helper() {}
//       ^ def other-helper

// A class named like a namespace in a qualified name.
class Other {}
//    ^ def other-class

// A class named like this file's namespace.
class Lib {}
//    ^ def lib-class

class Thing {}
//    ^ def other-thing

class Local {}
//    ^ def other-local

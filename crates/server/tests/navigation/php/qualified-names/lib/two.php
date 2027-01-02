<?php
// entry: php.imp.qualified-names
// A file with two namespaces has no namespace of its own to read `namespace\` with.
namespace Lib\A;

class Here {}
//    ^ def here-a

namespace Lib\B;

$h = new namespace\Here();
//                 ^ list here-a

# PHP

Classes, interfaces, traits, functions, methods, variables and parameters are recognised. A class
in the same namespace, or one a `use` names, jumps from any file. `$this->x`, `$this->m()` and
`self::m()` jump to a member of the enclosing class, while a static property `self::$count`
gives a list of one. A variable assigned more than once in a function gives a list of every
assignment. Variables assigned by `[$a, $b] = …` or `list($a, $b) = …` get no answer.

Any other method call is a list (`$w->draw()`, `Widget::make()`). A parameter type
(`Widget $p`, `?Widget $p`) puts that class's methods first. A variable set by `new Widget()`, a
typed property (`$this->w->draw()`) and a static call (`Widget::make()`) do not. Qualified names
(`\App\Models\User`) and `include` forms other than a quoted relative path give a list.
`use function` is ignored: the call jumps to a same-namespace function if there is one, and
otherwise gives a list or nothing.

Four answers are wrong. `extends`, `implements`, `instanceof` and a trait `use` inside a class
ignore the file's `use` import and jump to the same-namespace class. `count($xs)` jumps to a
variable `$count`, and a named argument `length:` jumps to a variable `$length`. Constants,
enum cases and catch variables are not recognised, and `composer.json` is not read.

> **Jump**: goes straight to one declaration. **List**: shows the candidates, best first, and the
> reader picks. **Outside answer**: says the name comes from outside the repository. **Card**: a
> reference card for a built-in name. **†**: read from the code, not yet run. The statuses are
> defined on the [index](../parser-support.md#statuses). Where a row has several entries, the
> statuses follow their order.

On this page: [Declarations](#declarations), [Uses](#uses), [Imports and namespaces](#imports-and-namespaces), [Documentation on hover](#documentation-on-hover), [Highlighting](#highlighting).

## Declarations

What is recognised as something you can jump to.

| Declaration | Example | Recognised | Status | Entry |
| --- | --- | --- | --- | --- |
| Class, interface or trait | `namespace Reports; new Bill()` with `Bill` in another file | Yes. A class in the same namespace jumps from any directory. Several give a list. | Works | `php.imp.namespace-siblings` |
| Function | `function helper() {}` then `helper();` | Yes. A call in the same file jumps to it. | Works | `all.def.lexical-scope-jump` |
| Variable | `$local = 3; use($local);` | Yes, in the whole function. A variable assigned more than once gives a list of every assignment. `foreach` keys and values bind. † | List | `php.def.function-wide-variables` |
| Array destructuring | `[$first, $second] = $items;`, `list($a, $b) = $items;` | No. `$first` and `$a` get nothing. | Gap, to fix | `php.def.array-destructuring` |
| Closure `use` and arrow-function parameters | `function ($v) use ($k) { return $v * $k; }`, `fn($w) => $w + $k` | Yes. A use jumps to it. | Works | `all.def.lexical-scope-jump` |
| Catch variable | `catch (Exception $e) { log($e); }` | No. Nothing, or a list of other `$e`. † | Gap, to fix | `php.def.catch-variable` |
| Constant and class constant | `class Tax { const RATE = 2; } … Tax::RATE` | No. Nothing or a list for `RATE`. `Tax` still jumps. † | Gap, to fix | `php.def.constants-not-indexed` |
| Enum case | `enum Suit { case Hearts; }` then `Suit::Hearts` | No. `Hearts` gets nothing. `Suit` jumps. | Gap, to fix | `php.def.constants-not-indexed` |

## Uses

What you get when you point at a name.

| You point at | Example | You get | Status | Entry |
| --- | --- | --- | --- | --- |
| `$this->x` and `self::m()` | `$this->total()`, `self::total()` | Jump to the member of the innermost class. Not found, `static::`, `parent::` and `$obj->x` give a list. | Works | `php.mem.this-and-self` |
| A static property through `self::` | `self::$count` | A list of one. | Gap, to fix | `php.mem.self-static-property` |
| A trait method through `$this` | `$this->hello()` with `hello` from a used trait | A list. | Works | `php.mem.this-and-self` |
| A method call on a parameter with a type | `function f(Widget $p) { $p->draw(); }`, `?Widget $p` | A list of every `draw`, with `Widget`'s first. Never a jump. | List | `all.mem.receiver-hint-orders-list` |
| A method call on a typed property | `private Widget $w;` then `$this->w->draw()` | A list of every `draw`, in no particular order of class. | Gap, to fix | `php.mem.typed-property-receiver` |
| A method call on a variable set by `new` | `$w = new Widget(); $w->draw();` | A list of every `draw`, in no particular order of class. | Works | `php.mem.this-and-self` |
| A static method | `Widget::make()` | A list, even with one candidate, without `Widget`'s first. | List | `php.mem.static-call-ordering` |
| The class before `::` | `Bill::cost()` and `$Bill::cost()` | `Bill` jumps to the class. `$Bill` jumps to the variable. | Works | `php.def.class-qualifier-vs-variable` |
| A function whose name a variable shares | `$count = count($xs);` | The call `count` jumps to the variable `$count`. | Wrong, to fix | `php.def.variable-and-function-share-a-name` |
| A named argument | `function g($length) { return array_slice([1, 2, 3], 0, length: 2); }` | The label `length` jumps to the parameter `$length`. | Wrong, to fix | `php.def.named-argument-label` |

## Imports and namespaces

How names from other files are found.

| Construct | Example | You get | Status | Entry |
| --- | --- | --- | --- | --- |
| A class `use` in a type position | `use Pricing\Bill; function f(Bill $b)` | Jump to the imported class, ahead of one in the same namespace. `new Bill()` too. | Works | `php.imp.class-use-precedence` |
| `extends`, `implements` and `instanceof` | `use Lib\Base; class Child extends Base {}` with `App\Base` beside it | Jump to `App\Base` instead of the imported `Lib\Base`. | Wrong, to fix | `php.imp.use-in-extends-implements-instanceof` |
| A trait `use` inside a class | `use Lib\Loggable; class Svc { use Loggable; }` with `App\Loggable` beside it | Jump to `App\Loggable` instead of the imported `Lib\Loggable`. | Wrong, to fix | `php.imp.trait-use-in-class` |
| `include` and `require` | `require_once 'helpers.php'; helper();` | Jump, for a quoted path relative to the file. `require('x.php')` and `__DIR__ . '/x.php'` are ignored: a list. † | Gap, to fix | `php.imp.literal-relative-include` |
| `use function` and `use const` | `use function Pricing\total; total();` | Ignored: a jump to a same-namespace function if there is one, otherwise a list or nothing. † | Gap, to fix | `php.imp.use-function-and-const` |
| Qualified names | `new \App\Models\User()` | A list of every `User`, never a jump. † | Gap, to fix | `php.imp.qualified-names` |
| Composer autoloading | `use Vendor\External;` | `composer.json` is not read. An outside answer for classes not in the repository; committed `vendor/` classes are found by namespace. | Not supported | `php.imp.composer-psr4` |

## Documentation on hover

What the hover card shows for a declaration.

| Comment | Example | You get | Status | Entry |
| --- | --- | --- | --- | --- |
| PHPDoc | `@param int $amount Amount in cents.` | The docblock, `//` or `#` comment, across `#[…]` attributes. Each tag is shown as a plain paragraph. | Limit | `php.doc.phpdoc-tags-literal` |

## Highlighting

What is coloured.

| Construct | Example | You get | Status | Entry |
| --- | --- | --- | --- | --- |
| PHP source | `<p><?php echo $x ?></p>` | The PHP is coloured. The HTML around it is plain. † | Gap, to fix | `php.hl.upstream-query` |
| A file with no extension that starts `<?php` | an extensionless script | Coloured and navigated as PHP. † | Works | `all.hl.php-open-tag-detection` |

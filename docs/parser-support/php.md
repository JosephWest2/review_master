# PHP

Classes, interfaces, traits, functions, methods, variables and parameters are recognised. A class
in the same namespace, or one a `use` names, jumps from any file. `$this->x`, `$this->m()`,
`self::m()` and `self::$count` jump to a member of the enclosing class, and so does
`static::$count` unless a subclass redeclares the property. A variable assigned more than once
in a function gives a list of every assignment, with one exception: inside its loop,
`foreach ($xs as $x)` is the only one. A loop value written `&$x` or inside `[…]` is like that
where nothing else in the function assigns `$x`, and one more assignment where something does.
Constants (`const`, `define`), class constants and enum cases jump from `self::` and from the
class's name.

Any other method call is a list (`$w->draw()`, `Widget::make()`). A parameter type
(`Widget $p`, `?Widget $p`) puts that class's methods first. A variable set by `new Widget()`, a
typed property (`$this->w->draw()`) and a static call (`Widget::make()`) do not.

`composer.json` is not read.

On this page: [Declarations](#declarations), [Uses](#uses), [Imports and namespaces](#imports-and-namespaces), [Documentation on hover](#documentation-on-hover), [Highlighting](#highlighting).

## Declarations

| Declaration | Example | Recognised | Status | Entry |
| --- | --- | --- | --- | --- |
| Class, interface or trait | `namespace Reports; new Bill()` with `Bill` in another file | Yes. A class in the same namespace jumps from any directory. Several give a list. | Works | `php.imp.namespace-siblings` |
| Function | `function helper() {}` then `helper();` | Yes. A call in the same file jumps to it. | Works | `all.def.lexical-scope-jump` |
| Variable | `$local = 3; use($local);` | Yes, in the whole function. A variable assigned more than once gives a list of every assignment. `foreach` keys and values bind, by reference too. Inside a closure that captures `$x` with `use ($x)` and also assigns it, a read lists what the capture names and the closure's assignments. † | List | `php.def.function-wide-variables` |
| Array destructuring | `[$first, $second] = $items;`, `list($a, $b) = $items;`, `foreach ($rows as [$a, $b])` | Yes, as an assignment of each element's variable. A key before `=>` is a use. A closure's `use ($a)` still names the enclosing `$a`. | Works | `php.def.array-destructuring` |
| Closure `use` and arrow-function parameters | `function ($v) use ($k) { return $v * $k; }`, `fn($w) => $w + $k` | Yes. A use jumps to it. | Works | `all.def.lexical-scope-jump` |
| Catch variable | `catch (Exception $e) { log($e); }` | Yes, inside its catch clause. A use after the clause does not find it. | Works | `php.def.catch-variable` |
| Constant and class constant | `class Tax { const RATE = 2; } … Tax::RATE`, `const TOP = 1;`, `define('TOP', 1);` | Yes. `self::RATE` and `Tax::RATE` jump to the constant of that class; one it inherits, `static::` and `parent::` give a list. A class outside the repository has its constants outside, and `Tax::class` gets nothing. A `define` is global wherever it is called. A global constant declared in more than one place, by `define` or `const`, is a list, unless the use's own file has the only `define` that reaches it: before the use, and not in a block the use is outside of. A namespaced `use const`, or a `const` in the use's own namespace, comes before them all. A `const` belongs to the namespace it is declared in, braced or not. | Works | `php.def.constants-not-indexed` |
| Enum case | `enum Suit { case Hearts; }` then `Suit::Hearts` | Yes, as a class constant. | Works | `php.def.constants-not-indexed` |

## Uses

| You point at | Example | You get | Status | Entry |
| --- | --- | --- | --- | --- |
| `$this->x` and `self::m()` | `$this->total()`, `self::total()` | Jump to the member of the innermost class. Not found, `static::m()`, `parent::` and `$obj->x` give a list. | Works | `php.mem.this-and-self` |
| A static property through `self::` | `self::$count`, `static::$count` | Jump to the property of the enclosing class, never to a method `count()`. Where a subclass redeclares it, `static::$count` lists the enclosing class's declaration and the redeclaring ones, since the code can run in the subclass. Through a class name (`Counter::$count`), a list of properties of that name. | Works | `php.mem.self-static-property` |
| A trait method through `$this` | `$this->hello()` with `hello` from a used trait | A list. | Works | `php.mem.this-and-self` |
| A method call on a parameter with a type | `function f(Widget $p) { $p->draw(); }`, `?Widget $p` | A list of every `draw`, with `Widget`'s first. Never a jump. | List | `all.mem.receiver-hint-orders-list` |
| A method call on a typed property | `private Widget $w;` then `$this->w->draw()` | A list of every `draw`, in no particular order of class. | Gap, to fix | `php.mem.typed-property-receiver` [#327](https://github.com/JosephWest2/review_master/issues/327) |
| A method call on a variable set by `new` | `$w = new Widget(); $w->draw();` | A list of every `draw`, in no particular order of class. | List | `all.mem.member-access-lists` |
| A static method | `Widget::make()` | A list, even with one candidate, without `Widget`'s first. | Gap, to fix | `php.mem.named-type-access` [#370](https://github.com/JosephWest2/review_master/issues/370) |
| A method's or function's own name, shared by a variable in it | `function download($id) { $download = …; }` | Never the variable. A function jumps to itself. A method gives the list every PHP method declaration gives: every method of that name in the repository, sometimes after a same-named property. | Works | `php.def.declaration-name-vs-variable` |
| A method's or property's own name, shared by a global function or class | `public function get_posts()` beside `function get_posts()`, `public $is_home` beside `function is_home()`, `public function PclZip()` beside `class PclZip` | Never a jump to the function or class: the list every PHP method declaration gives, which holds the method or property and can hold the function or class too, sometimes first. A call `get_posts()` still jumps to the function. | Works | `php.def.member-name-vs-global-name` |
| The class before `::` | `Bill::cost()` and `$Bill::cost()` | `Bill` jumps to the class. `$Bill` jumps to the variable. | Works | `php.def.class-qualifier-vs-variable` |
| A function whose name a variable shares | `$count = count($xs);` | The call `count` never names the variable or a property: here it gets nothing, as a built-in with no card. `$f()` calls through `$f` and jumps to the variable. | Works | `php.def.variable-and-function-share-a-name` |
| A named argument | `function g($length) { return array_slice([1, 2, 3], 0, length: 2); }` | A list of properties and methods named `length`, or nothing. Never the parameter `$length`. The callee's parameter is not looked up, even for a function in the repository. | Gap, to fix | `php.def.named-argument-label` [#425](https://github.com/JosephWest2/review_master/issues/425) |

## Imports and namespaces

| Construct | Example | You get | Status | Entry |
| --- | --- | --- | --- | --- |
| A class `use` in a type position | `use Pricing\Bill; function f(Bill $b)` | Jump to the imported class, ahead of one in the same namespace. `new Bill()` too. | Works | `php.imp.class-use-precedence` |
| `extends`, `implements` and `instanceof` | `use Lib\Base; class Child extends Base {}` with `App\Base` beside it | Jump to the imported `Lib\Base`, as in a type position. | Works | `php.imp.use-in-extends-implements-instanceof` |
| A trait `use` inside a class | `use Lib\Loggable; class Svc { use Loggable; }` with `App\Loggable` beside it | Jump to the imported `Lib\Loggable`. | Works | `php.imp.trait-use-in-class` |
| `include` and `require` | `require_once 'helpers.php'; helper();` | Jump, for a quoted path relative to the file, also in parentheses or after `__DIR__ .`. Other paths are not read. | Works | `php.imp.literal-relative-include` |
| `use function` and `use const` | `use function Pricing\total; total();` | `total()` jumps to `Pricing\total`, ahead of a same-namespace `total`. A built-in (`use function strlen;`) is outside. Until a function declared inside a `function_exists` guard is read ([#409](https://github.com/JosephWest2/review_master/issues/409)), a guarded namespaced function gets nothing, and a guarded global one (`use function tap;`) gets a list of methods of that name, or a wrong outside answer where there are none. `use const` is not read. | Works | `php.imp.use-function-and-const` |
| Qualified names | `new \App\Models\User()`, `new Models\User()`, `use App\Models\User;` | Jump to `User` in that namespace, read through a `use` alias or the file's namespace when the name has no leading `\`. Several give a list, and one not in the repository the list of every `User`. The namespaces in the name (`App`, `Models`) get nothing, except a first one that is a `use` alias. | Works | `php.imp.qualified-names` |
| Composer autoloading | `use Vendor\External;` | `composer.json` is not read. An outside answer for classes not in the repository; committed `vendor/` classes are found by namespace. | Not supported | `php.imp.composer-psr4` |

## Documentation on hover

| Comment | Example | You get | Status | Entry |
| --- | --- | --- | --- | --- |
| PHPDoc | `@param int $amount Amount in cents.` | The docblock, `//` or `#` comment, across `#[…]` attributes. Each tag is shown as a plain paragraph. | Limit | `php.doc.phpdoc-tags-literal` |

## Highlighting

| Construct | Example | You get | Status | Entry |
| --- | --- | --- | --- | --- |
| PHP source | `<p><?php echo $x ?></p>` | The PHP is coloured. The HTML around it is plain. † | Gap, to fix | `php.hl.upstream-query` [#337](https://github.com/JosephWest2/review_master/issues/337) |
| A file with no extension that starts `<?php` | an extensionless script | Coloured and navigated as PHP. † | Works | `all.hl.php-open-tag-detection` |

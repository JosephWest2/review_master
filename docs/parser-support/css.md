# CSS

Custom properties are followed: `var(--name)` leads to the declarations of `--name` in `.css`,
`.less`, `.scss`, `.vue`, `.svelte` and `.astro` files. Which declaration applies depends on the
page, so several always give a list. No other name in a stylesheet is a link.

SCSS, Vue, Svelte and Astro files are plain text otherwise, and their custom properties are still
links.

On this page: [Custom properties](#custom-properties), [Not read](#not-read), [Highlighting](#highlighting).

## Custom properties

| You point at | Example | You get | Status | Entry |
| --- | --- | --- | --- | --- |
| A property declared once | `color: var(--brand, var(--fallback))` | Jump to `--brand: …` in any file, with the line and the comment directly above it on hover. Upper and lower case differ. | Works | `css.def.custom-property` |
| A property declared several times | themes, media queries, copies under `dist/` | A list of every declaration, those in the same file first. | List | `css.def.several-declarations` |
| A registered property | `@property --angle { … }` | The rule is a declaration like any other. | Works | `css.def.property-rule` |
| SCSS and Less | `--gap: #{$space};`, a map key `--gap: 1rem,` on its own line | As in CSS. A name with an interpolation, `--#{$prefix}gap`, is plain text. | Works | `css.def.dialects` |
| Vue, Svelte and Astro | `<style>` and `style="--gap: 1rem"` | As in CSS. | Works | `css.def.components` |
| A property a skipped file spells | a minified copy with a line over 16 KiB | A list, marked "Index incomplete". | Works | `css.def.skipped-stylesheet` |

*Where used* on a declaration or a use lists every `var()` with that name.

## Not read

A property declared only in one of these places gets no answer, and one declared once in a
stylesheet and again here still jumps to the stylesheet.

| Place | Example | You get | Status | Entry |
| --- | --- | --- | --- | --- |
| Scripts | `getPropertyValue("--gap")`, `setProperty("--gap", x)`, `style={{ "--gap": x }}`, `var(--gap)` in a string | No link, and not under *Where used*. | Not supported | `css.def.scripts` |
| HTML, PHP and other templates | `<style>` and `style` in `.html` | No link. | Not supported | `css.def.html` |
| Uses without `var()` | `transition: --gap 1s`, `@container style(--gap: 1rem)`, `@media (--narrow)` | Plain text. | Limit | `css.def.uses-without-var` |

## Highlighting

| Format | Example | You get | Status | Entry |
| --- | --- | --- | --- | --- |
| CSS | `p { color: red; }` | Selectors, properties, at-rules and custom properties. `.scss` is plain text: its grammar loses comment colour after `!default` and maps, in 41% of the comment lines of Bootstrap and Primer. | Works | `css.hl.highlight-only` |
| Less | `.a { color: @c; }` | Everything CSS gets, plus variables, mixins, guards and `//` comments. After a construct the grammar does not read, such as a custom property with a computed name (`--@{p}-x:`) or a mixin with `;` between parameters, a comment can take code colours until the next rule. | Works<br>Limit | `less.hl.highlight-only`<br>`less.hl.unread-constructs` |

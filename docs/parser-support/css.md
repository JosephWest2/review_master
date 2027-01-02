# CSS

Custom properties are followed: `var(--name)` leads to the declarations of `--name` in `.css`,
`.less`, `.scss`, `.vue`, `.svelte` and `.astro` files. Which declaration applies depends on the
page, so several always give a list. No other name in a stylesheet is a link.

SCSS, Vue and Svelte files are [coloured without a grammar](highlight-only.md#without-a-grammar),
and Astro files are plain text. Their custom properties are links all the same.

On this page: [Custom properties](#custom-properties), [Not read](#not-read), [Highlighting](#highlighting).

## Custom properties

| You point at | Example | You get | Status | Entry |
| --- | --- | --- | --- | --- |
| A property declared once | `color: var(--brand, var(--fallback))` | Jump to `--brand: …` in any file, with the line and the comment directly above it on hover. Upper and lower case differ. | Works | `css.def.custom-property` |
| A property declared several times | themes, media queries, copies under `dist/` | A list of every declaration, those in the same file first. | List | `css.def.several-declarations` |
| A registered property | `@property --angle { … }` | The rule is a declaration like any other. | Works | `css.def.property-rule` |
| SCSS and Less | `--gap: #{$space};`, a map key `--gap: 1rem,` on its own line | As in CSS. | Works | `css.def.dialects` |
| A name beside an interpolation | `--#{$p}--gap: 1rem`, `.@{p}--btn:hover`, `var(--#{$p}--gap)` | Plain text: neither a declaration nor a use. | Works | `css.def.interpolation` |
| Vue, Svelte and Astro | `<style>` and `style="--gap: 1rem"` | As in CSS. | Works | `css.def.components` |
| A property a skipped file spells | a minified copy with a line over 16 KiB | A list, marked "Index incomplete". | Works | `css.def.skipped-stylesheet` |
| A comment | `/* --gap: 1rem; */`, `<!-- <i style="--gap: 1rem"> -->` | Plain text. `/*` right after a word starts no comment, because of `accept="image/*"`. | Works | `css.def.comments` |
| Text that looks like a declaration | `content: "; --gap: 1rem"`, the same in a script | Read as a declaration, because strings are not told apart from `style="…"`. No real file is known to have one. | Limit | `css.def.text-like-a-declaration` |

Stylesheets are indexed last and take the room that code leaves, so they never cost another language
its answers. Where the code alone goes over the [size limit](../budgets.md#index-size), up to 16 MiB
of the 2.5 GiB go to stylesheets instead of the last files of code.

*Where used* on a declaration or a use lists every `var()` with that name.

## Not read

A property declared only in one of these places gets no answer, and one declared once in a
stylesheet and again here still jumps to the stylesheet. So a jump can lead to a declaration that
does not apply at the use, where the general one comes from a script, a package or Sass: 11 of 72
jumps read in 8 projects, such as Directus, Primer and Carbon.

| Place | Example | You get | Status | Entry |
| --- | --- | --- | --- | --- |
| Scripts | `getPropertyValue("--gap")`, `setProperty("--gap", x)`, `style={{ "--gap": x }}`, `var(--gap)` in a string | No link, and not under *Where used*. | Not supported | `css.def.scripts` |
| HTML, PHP and other templates | `<style>` and `style` in `.html` | No link. | Not supported | `css.def.html` |
| Svelte directives and utility classes | `style:--gap={x}`, `class="[--gap:1rem]"` | Plain text. | Not supported | `css.def.directives-and-classes` |
| Names with escapes | `--gap\:wide: 1rem` | Plain text. | Limit | `css.def.escaped-names` |
| Uses without `var()` | `transition: --gap 1s`, `@container style(--gap: 1rem)`, `@media (--narrow)` | Plain text. | Limit | `css.def.uses-without-var` |

## Highlighting

| Format | Example | You get | Status | Entry |
| --- | --- | --- | --- | --- |
| CSS | `p { color: red; }` | Selectors, properties, at-rules and custom properties. `.scss` has [no grammar](highlight-only.md#without-a-grammar): the one for it loses comment colour after `!default` and maps, in 41% of the comment lines of Bootstrap and Primer. | Works | `css.hl.highlight-only` |
| Less | `.a { color: @c; }` | Everything CSS gets, plus variables, mixins, guards and `//` comments. After a construct the grammar does not read, such as a custom property with a computed name (`--@{p}-x:`) or a mixin with `;` between parameters, a comment can take code colours until the next rule. | Works<br>Limit | `less.hl.highlight-only`<br>`less.hl.unread-constructs` |

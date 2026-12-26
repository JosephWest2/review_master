# Highlight-only formats

Markdown, JSON, TOML, YAML, HTML, CSS, Less, shell scripts, SQL, XML, Dockerfiles, Makefiles, Lua,
HCL, Protocol Buffers, GraphQL, INI, FreeMarker and Fluent files are coloured but have no navigation.
Markdown source shows its block structure, but not emphasis or inline code. Rendered Markdown
colours fenced code in any language with a grammar or lexer.

On this page: [Highlighting](#highlighting), [Without a grammar](#without-a-grammar).

## Highlighting

| Format | Example | You get | Status | Entry |
| --- | --- | --- | --- | --- |
| Markdown source | `# Title` with `*em*` and `` `code` `` | Headings, list markers, link definitions and code blocks. Emphasis, inline code, inline links and fenced code are plain. | Limit | `md.hl.block-query-only` |
| Fences in rendered Markdown | a fence opening with `Python` | Coloured, for any language with a grammar or lexer, in any letter case. `mermaid` is drawn. Unknown names such as `console` and `diff` are plain. | Works | `md.hl.rendered-fence-highlighting` |
| JSON and JSON Lines | `{"k":42,"b":true}` | Keys, strings, numbers, `true`, `false` and `null`. | Works | `json.hl.highlight-only` |
| TOML | `k = 42 # note` | Keys, values, table headers and dates, also in `Cargo.lock` and `Pipfile`. | Works | `toml.hl.highlight-only` |
| YAML | `k: 42 # note` | Keys, scalars, tags and anchors. Anchors and aliases are not linked. | Works | `yaml.hl.highlight-only` |
| HTML | `<b class="test">x</b>` | Tags, attributes, strings and the doctype. Script and style bodies are plain. | Works | `html.hl.highlight-only` |
| CSS | `p { color: red; }` | Selectors, properties, at-rules and custom properties. `.scss` has [no grammar](#without-a-grammar): the one for it loses comment colour after `!default` and maps, in 41% of the comment lines of Bootstrap and Primer. | Works | `css.hl.highlight-only` |
| Less | `.a { color: @c; }` | Everything CSS gets, plus variables, mixins, guards and `//` comments. After a construct the grammar does not read, such as a custom property with a computed name (`--@{p}-x:`) or a mixin with `;` between parameters, a comment can take code colours until the next rule. | Works<br>Limit | `less.hl.highlight-only`<br>`less.hl.unread-constructs` |
| Shell | `if true; then echo yes; fi` | sh, bash, zsh, dash and ksh, with the bash grammar. Syntax only zsh has may lose colour. | Works | `sh.hl.highlight-only` |
| SQL | `SELECT count(*) FROM t -- note` | PostgreSQL, MySQL, SQLite and SQL Server: keywords, types, strings, numbers, comments, operators, called functions, and the table after `FROM`, `INTO`, `JOIN`, `UPDATE` and the like. Dollar-quoted and `BEGIN … END` bodies are coloured as SQL. Quoted names and variables are plain. Files `.sql`, `.ddl`, `.pgsql` and `.mysql`, and fences such as `sql`, `postgresql`, `mysql` and `tsql`. | Works | `sql.hl.lexer` |
| SQL by dialect | `SELECT t.user, year FROM t` | Read by a lexer, so a name spelled like a keyword or type is coloured as one, except after a dot. Text left open is coloured to the end of its line only. MySQL: backslash escapes in strings are read only in files that quote names with backticks, as dumps do. PostgreSQL: `a # b` reads `# b` as a comment, and the variable after `SELECT … INTO` as a table. SQL Server: a line starting `#temp` is a name, not a comment. `[…]` is a name up to the first `]` on its line, except right after a word, `)`, `[` or `]` or after `ARRAY`, where it is a PostgreSQL array or subscript, so the second element of `ARRAY[['a'],['b']]` is coloured as a name. | Limit | `sql.hl.lexer-limits` |
| XML | `<a href="x">&amp;</a>` | Attribute names and values, comments, entities, CDATA markers, the XML declaration and processing instructions. Element names and text are plain, as in HTML. Files such as `.xml`, `.svg`, `.xsd`, `.xsl`, `.csproj`, `.props`, `.targets`, `.plist`, `.resx` and `.xaml`. | Works | `xml.hl.highlight-only` |
| Dockerfile | `FROM alpine AS build` | Instructions, `AS`, variables, environment keys, strings, ports and comments, heredocs included. Files `Dockerfile`, `Dockerfile.*`, `Containerfile` and `.dockerfile`. Shell after `RUN` is plain. | Works | `dockerfile.hl.highlight-only` |
| Makefile | `CC := gcc # note` | Variables, functions, conditionals, targets and comments. Shell in recipe lines is plain, and a `define` body is coloured as one string. Files `Makefile`, `GNUmakefile`, `.mk` and `.mak`. An assignment to a computed name (`obj-$(CONFIG_X) +=`), or with parentheses in its value, is plain up to its end. | Works<br>Limit | `make.hl.highlight-only`<br>`make.hl.computed-names` |
| Lua | `local s = [[x]] -- note` | Keywords, strings and comments, long ones included, numbers, functions, fields and built-ins. | Works | `lua.hl.highlight-only` |
| HCL and Terraform | `name = "web-${var.env}"` | Block types, attributes, strings, and the code inside `${…}` and `%{…}`, in heredocs too. Files `.tf`, `.tfvars` and `.hcl`. | Works | `hcl.hl.highlight-only` |
| Protocol Buffers | `message M { string name = 1; }` | Keywords, types, fields, options, package names, strings, numbers and comments in `.proto` files. | Works | `proto.hl.highlight-only` |
| GraphQL | `query Q { user(id: "1") { name } }` | Keywords, types, fields, arguments, directives, strings, block strings and comments in `.graphql`, `.graphqls` and `.gql`. A backslash in a one-line string, as in `"\""`, leaves the rest of its line plain. | Works<br>Limit | `graphql.hl.highlight-only`<br>`graphql.hl.string-escapes` |
| INI | `[core]` and `k = v ; note` | Section headers, keys and comments. Values are plain. Files `.ini`, `.editorconfig`, `.gitconfig`, `.gitmodules` and `setup.cfg`. | Works | `ini.hl.highlight-only` |
| `.ftl` files | `<#if a>` or `quit = Quit` | Fluent when the first line that is neither blank nor a comment starts a message (`name =`) or term (`-name =`) and the file has no FreeMarker directive, macro call, comment or interpolation. A file of `#` comments only is Fluent too. Anything else is FreeMarker. `.ftlh` and `.ftlx` files are told apart the same way. The reader shows `ftl` for both. | Works | `ftl.hl.told-apart-by-content` |
| FreeMarker | `<#if a?size gt 1>${a[0]}</#if>` | Directives, macro calls, interpolations, comments, strings, numbers, operators, built-ins and called functions, in the `<#…>` or the `[#…]` syntax, whichever the first directive uses. The HTML or other text around them is plain, and so are `[=…]` interpolations and a tag that never closes. | Works | `ftl.hl.freemarker` |
| Fluent | `quit = Quit { -brand }` | Message, attribute and variant names, terms, functions, strings, numbers and comments. Message text is plain. | Works | `ftl.hl.fluent` |

## Without a grammar

[These languages](../parser-support.md#what-colours-a-language) are coloured from syntax
definitions. A definition is added only if its licence allows shipping it, which leaves out F#,
Fortran, Jinja2, Nim and Racket. A name that other languages use too, such as `.m`, is coloured
only when a line of the file shows its language, and `.conf` never is.

| Case | Example | You get | Status | Entry |
| --- | --- | --- | --- | --- |
| A file | `def area(x)` in `a.rb` | The text first, then its colours: comments, strings, keywords, numbers and declared names, with embedded code such as a `<script>` in Vue. | Works | `fallback.hl.after-the-text` |
| Time | a stylesheet with a 500-character name | Plain when the file takes longer than 3 seconds. Ordinary large files can, such as Scala's `Types.scala` (5,528 lines), and one odd line can take minutes. | Limit | `fallback.hl.time-limit` |
| Peek and fences | a Ruby file in Peek | Peek has colours once the file has been opened. Fences in rendered Markdown are plain. | Limit | `fallback.hl.peek-and-fences` |

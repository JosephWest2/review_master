# Highlight-only formats

Markdown, JSON, TOML, YAML, HTML, CSS, shell scripts and SQL are coloured but have no navigation.
Markdown source shows its block structure, but not emphasis or inline code. Rendered Markdown
colours fenced code in any language the viewer knows.

On this page: [Highlighting](#highlighting).

## Highlighting

| Format | Example | You get | Status | Entry |
| --- | --- | --- | --- | --- |
| Markdown source | `# Title` with `*em*` and `` `code` `` | Headings, list markers, link definitions and code blocks. Emphasis, inline code, inline links and fenced code are plain. | Limit | `md.hl.block-query-only` |
| Fences in rendered Markdown | a fence opening with `Python` | Coloured, for any language the viewer knows, in any letter case. `mermaid` is drawn. Unknown names such as `console` and `diff` are plain. | Works | `md.hl.rendered-fence-highlighting` |
| JSON and JSON Lines | `{"k":42,"b":true}` | Keys, strings, numbers, `true`, `false` and `null`. | Works | `json.hl.highlight-only` |
| TOML | `k = 42 # note` | Keys, values, table headers and dates, also in `Cargo.lock` and `Pipfile`. | Works | `toml.hl.highlight-only` |
| YAML | `k: 42 # note` | Keys, scalars, tags and anchors. Anchors and aliases are not linked. | Works | `yaml.hl.highlight-only` |
| HTML | `<b class="test">x</b>` | Tags, attributes, strings and the doctype. Script and style bodies are plain. | Works | `html.hl.highlight-only` |
| CSS | `p { color: red; }` | Selectors, properties, at-rules and custom properties. `.scss` and `.less` are not recognised. | Works | `css.hl.highlight-only` |
| Shell | `if true; then echo yes; fi` | sh, bash, zsh, dash and ksh, with the bash grammar. Syntax only zsh has may lose colour. | Works | `sh.hl.highlight-only` |
| SQL | `SELECT count(*) FROM t -- note` | PostgreSQL, MySQL, SQLite and SQL Server: keywords, types, strings, numbers, comments, operators, called functions, and the table after `FROM`, `INTO`, `JOIN`, `UPDATE` and the like. Dollar-quoted and `BEGIN … END` bodies are coloured as SQL. Quoted names and variables are plain. Files `.sql`, `.ddl`, `.pgsql` and `.mysql`, and fences such as `sql`, `postgresql`, `mysql` and `tsql`. | Works | `sql.hl.lexer` |
| SQL by dialect | `SELECT t.user, year FROM t` | Read by a lexer, so a name spelled like a keyword or type is coloured as one, except after a dot. Text left open is coloured to the end of its line only. MySQL: backslash escapes in strings are read only in files that quote names with backticks, as dumps do. PostgreSQL: `a # b` reads `# b` as a comment, and the variable after `SELECT … INTO` as a table. SQL Server: a line starting `#temp` is a name, not a comment. `[…]` is a name up to the first `]` on its line, except right after a word, `)`, `[` or `]` or after `ARRAY`, where it is a PostgreSQL array or subscript, so the second element of `ARRAY[['a'],['b']]` is coloured as a name. | Limit | `sql.hl.lexer-limits` |

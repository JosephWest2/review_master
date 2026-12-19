# Highlight-only formats

Markdown, JSON, TOML, YAML, HTML, CSS and shell scripts are coloured but have no navigation.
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

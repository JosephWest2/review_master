; Review Master's highlight query for tree-sitter-hcl, which ships none.
; Strings are captured piece by piece so that interpolated code keeps its own colour.

(comment) @comment

[
  (quoted_template_start)
  (quoted_template_end)
  (template_literal)
  (heredoc_start)
  (heredoc_identifier)
] @string

[
  (template_interpolation_start)
  (template_interpolation_end)
  (template_directive_start)
  (template_directive_end)
  (strip_marker)
] @punctuation.special

[
  "for"
  "endfor"
  "in"
  "if"
  "else"
  "endif"
] @keyword

(numeric_lit) @number
(bool_lit) @boolean
(null_lit) @constant

; `resource "aws_instance" "web" {`: the block type reads as a keyword.
(block (identifier) @keyword)

(attribute (identifier) @property)
(object_elem key: (expression (variable_expr (identifier) @property)))
(get_attr (identifier) @property)
(function_call (identifier) @function)

[
  "!"
  "*"
  "/"
  "%"
  "+"
  "-"
  ">"
  ">="
  "<"
  "<="
  "=="
  "!="
  "&&"
  "||"
  "?"
  ":"
  "=>"
  "="
] @operator

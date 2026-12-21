; Review Master's highlight query for tree-sitter-graphql, which ships none.

(comment) @comment
(string_value) @string
(int_value) @number
(float_value) @number
(boolean_value) @boolean
(null_value) @constant
(enum_value) @constant

[
  "query"
  "mutation"
  "subscription"
  "fragment"
  "on"
  "schema"
  "extend"
  "scalar"
  "type"
  "interface"
  "implements"
  "union"
  "enum"
  "input"
  "directive"
  "repeatable"
] @keyword

(named_type (name) @type)
[
  (object_type_definition (name) @type)
  (object_type_extension (name) @type)
  (interface_type_definition (name) @type)
  (interface_type_extension (name) @type)
  (enum_type_definition (name) @type)
  (enum_type_extension (name) @type)
  (union_type_definition (name) @type)
  (union_type_extension (name) @type)
  (scalar_type_definition (name) @type)
  (scalar_type_extension (name) @type)
  (input_object_type_definition (name) @type)
  (input_object_type_extension (name) @type)
]
(fragment_name (name) @function)
(operation_definition (name) @function)
(field (name) @property)
(field (alias (name) @property))
(field_definition (name) @property)
(input_value_definition (name) @property)
(object_field (name) @property)
(argument (name) @property)
(directive "@" @attribute (name) @attribute)
(directive_definition "@" @attribute (name) @attribute)

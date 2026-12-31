//! What a list of names calls a declaration, from its place in the tree. Navigation goes
//! by `Kind` alone, and does not read this.
use super::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub(in super::super) enum Symbol {
    /// Local, or a field, variable, module, label or type parameter.
    #[default]
    Unlisted,
    Function,
    Method,
    Type,
    Class,
    Interface,
    Struct,
    Enum,
    Trait,
    Union,
    Record,
    Constant,
    Macro,
    /// A prototype in C, whose definition can be elsewhere.
    Declaration,
}

impl Symbol {
    pub fn word(self) -> &'static str {
        match self {
            Self::Unlisted => "",
            Self::Function => "function",
            Self::Method => "method",
            Self::Type => "type",
            Self::Class => "class",
            Self::Interface => "interface",
            Self::Struct => "struct",
            Self::Enum => "enum",
            Self::Trait => "trait",
            Self::Union => "union",
            Self::Record => "record",
            Self::Constant => "constant",
            Self::Macro => "macro",
            Self::Declaration => "declaration",
        }
    }
    /// The kind of type that a node declares.
    fn of_type(node: Node<'_>) -> Option<Self> {
        Some(match node.kind() {
            "class"
            | "class_declaration"
            | "abstract_class_declaration"
            | "class_definition"
            | "class_specifier" => Self::Class,
            "interface_declaration" | "interface_type" => Self::Interface,
            "struct_specifier" | "struct_item" | "struct_declaration" | "struct_type" => {
                Self::Struct
            }
            "enum_specifier" | "enum_item" | "enum_declaration" => Self::Enum,
            "trait_item" | "trait_declaration" => Self::Trait,
            "union_specifier" | "union_item" => Self::Union,
            "record_declaration" => Self::Record,
            _ => return None,
        })
    }
}

/// `class API Store { … }`: the grammar does not know the macro, and reads a function
/// that returns a class `API` and has no parameters, which no function lacks. Gives the
/// class and its name. With a base, the function is called like the base.
fn exported_class(node: Node<'_>) -> Option<(Node<'_>, Node<'_>)> {
    let of = |field| node.child_by_field_name(field);
    let (class, name) = (of("type")?, of("declarator")?);
    if node.kind() != "function_definition"
        || !matches!(class.kind(), "class_specifier" | "struct_specifier")
        || class.child_by_field_name("body").is_some()
        || name.kind() == "function_declarator"
    {
        return None;
    }
    let between = class.next_named_sibling().filter(|node| node.is_error());
    let name = between.map_or(Some(name), |error| error.named_child(0))?;
    (name.kind() == "identifier").then_some((class, name))
}

impl<'s> Site<'_, '_, 's> {
    /// The body and the kind of a class behind an export macro, if this is its name.
    pub(super) fn exported(&self) -> Option<(std::ops::Range<u32>, Symbol)> {
        if self.grammar != Grammar::Cpp {
            return None;
        }
        let near = self.ancestors.iter().rev().take(2);
        let node = near
            .map(|e| e.node)
            .find(|n| n.kind() == "function_definition")?;
        let (class, name) = exported_class(node)?;
        let body = node.child_by_field_name("body")?;
        (name == self.node).then_some((range(body), Symbol::of_type(class)?))
    }

    /// The C++ namespace around it.
    pub(super) fn namespace(&self) -> Option<&'s str> {
        let mut outer = self.ancestors.iter().rev();
        let around = outer.find(|e| e.node.kind() == "namespace_definition")?;
        field_text(around.node, "name", self.source)
    }

    /// For the declaration that `ancestors[i]` makes of this name.
    pub(super) fn symbol(&self, i: usize, kind: Kind) -> Symbol {
        let (declares, outer) = (self.ancestors[i].node, &self.ancestors[..i]);
        let cpp = self.grammar == Grammar::Cpp;
        // Members of a class are found by its name, also if a function makes the class.
        let class = |node: Node<'_>| {
            ty(node.kind()) || node.kind() == "impl_item" || cpp && exported_class(node).is_some()
        };
        let accessor =
            |kind| matches!(kind, "accessor_declaration" | "anonymous_method_expression");
        let around = outer.iter().rev().map(|e| e.node);
        let inside = around
            .into_iter()
            .find(|node| class(*node) || function(node.kind()) || accessor(node.kind()))
            .is_some_and(|node| !class(node));
        let expression = matches!(
            declares.kind(),
            "function_expression" | "generator_function" | "class"
        );
        // These are known in all of the file, wherever they stand.
        let global = kind == Kind::Macro && !matches!(self.grammar, Grammar::Rust)
            || self.node.kind() == "string_content";
        if inside && !global || expression {
            return Symbol::Unlisted;
        }
        match kind {
            Kind::Function if declares.kind() == "member_expression" => {
                let value = outer
                    .last()
                    .and_then(|e| e.node.child_by_field_name("right"));
                value.map_or(Symbol::Function, |value| {
                    assigned(value).unwrap_or(Symbol::Constant)
                })
            }
            // The other name is that of a base.
            Kind::Function if cpp && exported_class(declares).is_some() => self
                .exported()
                .map_or(Symbol::Unlisted, |(_, symbol)| symbol),
            Kind::Function | Kind::Method | Kind::Declaration
                if cpp && let Some(class) = self.class(outer) =>
            {
                self.method(i, class)
            }
            Kind::Function => Symbol::Function,
            Kind::Method => Symbol::Method,
            Kind::Constant => Symbol::Constant,
            Kind::Macro => Symbol::Macro,
            Kind::Declaration => Symbol::Declaration,
            Kind::Type => {
                let named = declares.child_by_field_name("type");
                Symbol::of_type(declares)
                    .or_else(|| named.and_then(Symbol::of_type))
                    .unwrap_or(Symbol::Type)
            }
            Kind::Variable | Kind::Field => self.value(i),
            _ => Symbol::Unlisted,
        }
    }

    /// The name of the C++ class whose member this is, or none if that has no name.
    fn class(&self, outer: &[Edge<'_>]) -> Option<&'s str> {
        let mut around = outer.iter().rev().map(|e| e.node).filter(|node| {
            ty(node.kind())
                || node.kind() == "namespace_definition"
                || exported_class(*node).is_some()
        });
        let node = around
            .next()
            .filter(|node| node.kind() != "namespace_definition")?;
        let name = exported_class(node).map(|(_, name)| &self.source[name.byte_range()]);
        name.or_else(|| field_text(node, "name", self.source))
            .or(Some(""))
    }

    /// A function of a C++ class. The grammar reads `int count GUARDED_BY(lock)` as one
    /// too, without a type or with an error for the name of the field, and `API int go()`
    /// with one for the type. Only the capitals tell which of the two is the macro.
    fn method(&self, i: usize, class: &str) -> Symbol {
        let small = |node: Node<'_>| {
            self.source[node.byte_range()].contains(|c: char| c.is_ascii_lowercase())
        };
        let within = self.ancestors[i + 1..].iter().map(|e| e.node);
        let errors = (within.chain([self.node]))
            .filter_map(|node| node.prev_named_sibling().filter(|node| node.is_error()));
        let (mut field, mut other) = (false, false);
        for error in errors {
            field |= small(error);
            // The function itself, as in `Store(int a) : count(a)`.
            let mut parts = error.walk();
            other |= (error.named_children(&mut parts)).any(|n| n.kind().ends_with("_declarator"));
        }
        let typed = self.ancestors[i].node.child_by_field_name("type").is_some();
        let named = class.rsplit("::").next() == Some(&self.source[self.node.byte_range()]);
        let cpp = self.grammar == Grammar::Cpp;
        match named || !other && (cpp && small(self.node) || typed && !field) {
            true => Symbol::Method,
            false => Symbol::Unlisted,
        }
    }

    /// A variable or field, which is listed if it holds a function or never changes.
    fn value(&self, i: usize) -> Symbol {
        let (declares, outer) = (self.ancestors[i].node, &self.ancestors[..i]);
        let constant = |is: bool| {
            if is {
                Symbol::Constant
            } else {
                Symbol::Unlisted
            }
        };
        // The words before the type, such as `static` and `const`.
        let says = |node: Node<'_>, word: &str| {
            let mut parts = node.walk();
            node.children(&mut parts).any(|part| {
                matches!(
                    part.kind(),
                    "modifier" | "modifiers" | "type_qualifier" | "storage_class_specifier"
                ) && self.source[part.byte_range()]
                    .split_whitespace()
                    .any(|w| w == word)
            })
        };
        match self.grammar {
            Grammar::Javascript | Grammar::Jsx | Grammar::Typescript | Grammar::Tsx => {
                let field = matches!(
                    declares.kind(),
                    "field_definition" | "public_field_definition"
                );
                if !field && declares.kind() != "variable_declarator" {
                    return Symbol::Unlisted;
                }
                let value = (self.ancestors.len() == i + 1)
                    .then(|| declares.child_by_field_name("value"))
                    .flatten();
                let list = outer
                    .last()
                    .and_then(|e| e.node.child_by_field_name("kind"));
                value.and_then(assigned).unwrap_or(constant(
                    !field && list.is_some_and(|word| word.kind() == "const"),
                ))
            }
            // Only how it is written says it.
            Grammar::Python => constant(
                declares.kind() == "assignment" && {
                    let name = &self.source[self.node.byte_range()];
                    name.contains(char::is_uppercase) && !name.contains(char::is_lowercase)
                },
            ),
            Grammar::Java => constant(outer.last().is_some_and(|e| {
                e.node.kind() == "field_declaration"
                    && says(e.node, "static")
                    && says(e.node, "final")
            })),
            Grammar::CSharp => {
                let field = outer
                    .iter()
                    .rev()
                    .find(|e| e.node.kind() == "field_declaration");
                constant(field.is_some_and(|e| {
                    says(e.node, "const") || says(e.node, "static") && says(e.node, "readonly")
                }))
            }
            Grammar::C | Grammar::Cpp => {
                // From the name outwards: `*f()` is a function, `(*f)()` a pointer.
                let shape = self.ancestors[i + 1..].iter().rev().map(|e| e.node);
                let shape = shape.into_iter().find(|n| {
                    matches!(
                        n.kind(),
                        "function_declarator" | "pointer_declarator" | "reference_declarator"
                    )
                });
                let member = self.class(outer).is_some();
                match shape.map(|n| n.kind()) {
                    Some("function_declarator") if member => {
                        self.method(i, self.class(outer).unwrap_or_default())
                    }
                    Some("function_declarator" | "reference_declarator") => Symbol::Unlisted,
                    // `const char *name` can point elsewhere. A constant member of
                    // each object is a field.
                    _ => constant(
                        says(declares, "constexpr")
                            || says(shape.unwrap_or(declares), "const")
                                && (!member || says(declares, "static")),
                    ),
                }
            }
            _ => Symbol::Unlisted,
        }
    }
}

/// What a JavaScript name is by the value it gets, if that is a function or class.
fn assigned(mut value: Node<'_>) -> Option<Symbol> {
    while matches!(
        value.kind(),
        "parenthesized_expression" | "as_expression" | "satisfies_expression"
    ) {
        value = value.named_child(0)?;
    }
    if function(value.kind()) {
        return Some(Symbol::Function);
    }
    Symbol::of_type(value)
}

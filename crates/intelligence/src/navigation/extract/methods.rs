//! Associate an instance call with the declaration of its receiver. Resolve
//! local methods once, while the syntax tree is available. A named import
//! has no destination until its file has a path in a particular snapshot.
mod modules;
mod scopes;
use super::*;
use modules::{Export, Modules};
use scopes::Scopes;

#[derive(Default)]
pub(in crate::navigation) struct Facts {
    // Source byte, then a slot in definitions[method name] or in imports.
    calls: Box<[(u32, Target)]>,
    exports: Box<[Export]>,
    written_imports: Box<[Box<str>]>,
    scopes: Box<[Scopes]>,
}

enum Target {
    Local(u32),
    Import { slot: u16, constructor: bool },
}

impl Facts {
    pub(in crate::navigation) fn estimated_bytes(&self) -> usize {
        size_of::<Self>()
            + size_of_val(&*self.calls)
            + size_of_val(&*self.exports)
            + size_of_val(&*self.written_imports)
            + self.written_imports.iter().map(|s| s.len()).sum::<usize>()
            + self
                .scopes
                .iter()
                .map(Scopes::estimated_bytes)
                .sum::<usize>()
    }
}

#[derive(Default)]
pub(super) struct Collector<'s> {
    pub(super) saved: SavedWriters<'s>,
    bindings: HashMap<u32, Binding>,
    calls: Vec<(usize, Receiver)>,
    members: HashMap<(u32, &'s str), Option<u32>>,
    invalid_classes: HashSet<u32>,
    interfaces: HashSet<u32>,
    modules: Modules<'s>,
    writes: Vec<(usize, Write<'s>)>,
    exposed: HashSet<u32>,
    computed_target: bool,
    pub(super) explicit_receiver: bool,
    computed_copies: HashSet<u32>,
    saved_receivers: HashMap<u32, HashSet<(u32, bool)>>,
    unsupported: HashSet<&'s str>,
    pub(super) uncertain: bool,
}

const MAX_WRITES: usize = 100_000;

enum Write<'s> {
    Direct(Option<&'s str>),
    Copy,
    Prototype(Option<&'s str>),
}

struct Binding {
    owner: Owner,
    ready: std::ops::Range<u32>,
}

#[derive(Clone, Copy)]
enum Receiver {
    Variable(u32),
    New(Owner),
}

// Resolve at the annotation or initializer, even if a later call is in
// a different scope. A function can construct an outer class declared later.
#[derive(Clone, Copy)]
struct Owner {
    byte: u32,
    // A type annotation has no initializer. For new, the nearest enclosing
    // function starts one byte before this value (zero at script level).
    function: Option<u32>,
}

fn byte(node: Node<'_>) -> u32 {
    node.start_byte() as u32
}

fn ungroup(mut node: Node<'_>) -> Option<Node<'_>> {
    while node.kind() == "parenthesized_expression" {
        node = node
            .named_children(&mut node.walk())
            .find(|n| !n.is_extra())?;
    }
    Some(node)
}

fn has(node: Node<'_>, kind: &str) -> bool {
    node.children(&mut node.walk()).any(|c| c.kind() == kind)
}

pub(super) fn legacy_accessor(name: &str) -> bool {
    matches!(name, "__defineGetter__" | "__defineSetter__")
}

// Only decode literal fragments and escapes that can spell an accessor.
// In particular, a template substitution is never a literal fragment.
pub(super) fn escaped_accessor(key: Node<'_>, source: &str) -> bool {
    if !matches!(key.kind(), "string" | "template_string") || key.byte_range().len() > 512 {
        return false;
    }
    let mut name = String::new();
    for part in key.named_children(&mut key.walk()) {
        let text = &source[part.byte_range()];
        match part.kind() {
            "string_fragment" => name.push_str(text),
            "escape_sequence" => {
                let Some(escape) = text.strip_prefix('\\') else {
                    return false;
                };
                let (digits, radix) = match escape {
                    "\n" | "\r" | "\r\n" | "\u{2028}" | "\u{2029}" => continue,
                    "b" | "f" | "n" | "r" | "t" | "v" => return false,
                    _ if escape.starts_with(['x', 'u']) => {
                        (escape[1..].trim_matches(['{', '}']), 16)
                    }
                    _ if escape.starts_with(|c: char| c.is_ascii_digit()) => (escape, 8),
                    _ => {
                        name.push_str(escape);
                        continue;
                    }
                };
                let Ok(byte) = u8::from_str_radix(digits, radix) else {
                    return false;
                };
                name.push(char::from(byte));
            }
            _ => return false,
        }
    }
    legacy_accessor(&name)
}

// A destructured argument or exception has no local initializer to tell
// us which class can be affected. Look past nested patterns and defaults.
fn parameter_pattern(site: &Site<'_, '_, '_>) -> bool {
    let parent = site
        .ancestors
        .iter()
        .rev()
        .map(|edge| edge.node.kind())
        .find(|kind| !kind.ends_with("_pattern"));
    matches!(
        parent,
        Some("formal_parameters" | "required_parameter" | "optional_parameter" | "catch_clause")
    )
}

// These literal keys cannot select a constructor, prototype or accessor.
pub(super) fn scalar_key(key: Node<'_>) -> bool {
    let value = if key.kind() == "computed_property_name" {
        key.named_children(&mut key.walk())
            .find(|n| !n.is_extra())
            .unwrap_or(key)
    } else {
        key
    };
    matches!(
        javascript_value(value).kind(),
        "number" | "true" | "false" | "null"
    )
}

// The value of a branch can flow directly into a variable. Stop at a
// container or call, since the variable then holds a different object.
fn destination(site: &Site<'_, '_, '_>) -> Option<u32> {
    for edge in site.ancestors.iter().rev() {
        match edge.node.kind() {
            "variable_declarator" => {
                let name = edge.node.child_by_field_name("name")?;
                return (name.kind() == "identifier").then(|| byte(name));
            }
            kind if javascript_wrapper(kind) => {}
            "sequence_expression" | "binary_expression" | "ternary_expression" => {}
            _ => break,
        }
    }
    None
}

// These calls store their arguments in array slots just like [a, b].
fn array_values(call: Node<'_>, source: &str) -> bool {
    let Some(callee) = call
        .child_by_field_name("function")
        .or_else(|| call.child_by_field_name("constructor"))
        .map(javascript_value)
    else {
        return false;
    };
    let mut choices = JavascriptChoices::default();
    if choices.builtin(callee, source) == Some("Array") {
        return true;
    }
    let Some(object) = callee.child_by_field_name("object").map(javascript_value) else {
        return false;
    };
    match javascript_member_name(callee, source) {
        Some("of") => choices.builtin(object, source) == Some("Array"),
        Some("concat") => matches!(object.kind(), "array" | "call_expression"),
        _ => false,
    }
}

fn enclosing_class(site: &Site<'_, '_, '_>) -> Option<u32> {
    let owner = site.ancestors.iter().rev().find(|e| {
        matches!(
            e.node.kind(),
            "class_declaration" | "class" | "abstract_class_declaration"
        )
    })?;
    Some(byte(owner.node.child_by_field_name("name")?))
}

// Ordinary functions introduce arguments even without a parameter.
// Arrows alone leave the surrounding binding visible.
fn implicit_arguments(name: Node<'_>, site: &Site<'_, '_, '_>) -> bool {
    &site.source[name.byte_range()] == "arguments"
        && site.ancestors.iter().any(|edge| {
            let kind = edge.node.kind();
            function(kind) && kind != "arrow_function"
        })
}

fn constructor<'t>(node: Node<'t>, site: &Site<'_, '_, '_>) -> Option<(Owner, Node<'t>)> {
    let node = ungroup(node)?;
    if node.kind() != "new_expression" {
        return None;
    }
    let name = ungroup(node.child_by_field_name("constructor")?)?;
    (name.kind() == "identifier" && !implicit_arguments(name, site)).then(|| {
        (
            Owner {
                byte: byte(name),
                function: Some(
                    site.ancestors
                        .iter()
                        .rev()
                        .find(|e| function(e.node.kind()))
                        .map_or(0, |e| byte(e.node) + 1),
                ),
            },
            name,
        )
    })
}

fn binding(site: &Site<'_, '_, '_>, def: &Definition) -> Option<Binding> {
    let [.., outer, parent] = site.ancestors else {
        return None;
    };
    let decl = parent.node;
    let annotation = || {
        let ty = decl.child_by_field_name("type")?;
        let name = ty.named_children(&mut ty.walk()).find(|n| !n.is_extra())?;
        (name.kind() == "type_identifier").then_some(name)
    };
    match (def.kind, decl.kind(), outer.node.kind(), site.field) {
        (Kind::Variable, "variable_declarator", "lexical_declaration", "name") => {
            let (owner, name) = constructor(decl.child_by_field_name("value")?, site)?;
            if decl.child_by_field_name("type").is_some()
                && site.source[annotation()?.byte_range()] != site.source[name.byte_range()]
            {
                return None;
            }
            let end = site
                .ancestors
                .iter()
                .rev()
                .nth(2)
                .filter(|e| matches!(e.node.kind(), "switch_case" | "switch_default"))
                .map_or(def.scope.end, |e| e.node.end_byte() as u32);
            Some(Binding {
                owner,
                ready: decl.end_byte() as u32..end,
            })
        }
        (Kind::Parameter, "required_parameter", "formal_parameters", "pattern") => {
            let function_node = site.ancestors.iter().rev().nth(2)?.node;
            if !function(function_node.kind()) || decl.child_by_field_name("value").is_some() {
                return None;
            }
            Some(Binding {
                owner: Owner {
                    byte: byte(annotation()?),
                    function: None,
                },
                ready: range(function_node.child_by_field_name("body")?),
            })
        }
        _ => None,
    }
}

impl<'s> Collector<'s> {
    pub(super) fn definition(&mut self, site: &Site<'_, '_, 's>, def: &Definition, slot: usize) {
        if site.node.kind() == "identifier"
            && let Some(b) = binding(site, def)
        {
            self.bindings.insert(byte(site.node), b);
        }
        let [.., class, body, member] = site.ancestors else {
            return;
        };
        let interface =
            class.node.kind() == "interface_declaration" && body.node.kind() == "interface_body";
        if !(interface
            || class.node.kind() == "class_declaration" && body.node.kind() == "class_body")
            || site.node.kind() != "property_identifier"
            || has(member.node, "static")
        {
            return;
        }
        let Some(class) = class.node.child_by_field_name("name") else {
            return;
        };
        let name = &site.source[site.node.byte_range()];
        let method = def.kind == Kind::Method
            && (member.node.kind() == "method_definition"
                || interface && member.node.kind() == "method_signature")
            && name != "constructor"
            && !has(member.node, "?")
            && !has(member.node, "get")
            && !has(member.node, "set");
        // Fields, accessors, overload signatures and duplicate methods all
        // prevent a single destination, regardless of declaration order.
        self.members
            .entry((byte(class), name))
            .and_modify(|slot| *slot = None)
            .or_insert(method.then_some(slot as u32));
    }

    pub(super) fn call(&mut self, site: &Site<'_, '_, '_>, pos: usize) {
        let [.., call, member] = site.ancestors else {
            return;
        };
        if call.node.kind() != "call_expression"
            || member.node.kind() != "member_expression"
            || member.field != "function"
            || site.field != "property"
        {
            return;
        }
        let Some(object) = member.node.child_by_field_name("object").and_then(ungroup) else {
            return;
        };
        let receiver = if object.kind() == "identifier" {
            if implicit_arguments(object, site) {
                return;
            }
            Receiver::Variable(byte(object))
        } else if let Some((owner, _)) = constructor(object, site) {
            Receiver::New(owner)
        } else {
            return;
        };
        self.calls.push((pos, receiver));
    }

    pub(super) fn write(&mut self, pos: usize, write: &JavascriptWrite<'_>, source: &'s str) {
        // Many targets can share one large source in Object.assign. Stop
        // inferring before expanding that product into unbounded storage.
        let count = match write {
            JavascriptWrite::Members {
                prototype: false,
                keys,
                ..
            } => keys.len(),
            _ => 1,
        };
        if self.uncertain || self.writes.len() + count > MAX_WRITES {
            self.uncertain = true;
            return;
        }
        match write {
            JavascriptWrite::Binding => self.writes.push((pos, Write::Direct(None))),
            JavascriptWrite::Alias => self.writes.push((pos, Write::Copy)),
            JavascriptWrite::Members {
                prototype: true,
                keys,
                ..
            } => {
                let key = match keys.as_ref() {
                    [Some(key)] => Some(&source[key.byte_range()]),
                    _ => None,
                };
                self.writes.push((pos, Write::Prototype(key)));
            }
            JavascriptWrite::Members { keys, .. } => {
                self.writes.extend(
                    keys.iter()
                        .map(|k| (pos, Write::Direct(k.map(|n| &source[n.byte_range()])))),
                );
            }
        }
    }

    // Only defer a simple local copy. Other stores and complex targets
    // follow the ordinary conservative alias path.
    pub(super) fn defer_receiver(&mut self, site: &Site<'_, '_, '_>, receiver: Node<'_>) -> bool {
        let Some(local) = destination(site) else {
            return false;
        };
        let mut receiver = javascript_value(receiver);
        let prototype = javascript_member_name(receiver, site.source) == Some("prototype");
        if prototype {
            let Some(owner) = receiver.child_by_field_name("object") else {
                return false;
            };
            receiver = javascript_value(owner);
        }
        if receiver.kind() != "identifier" {
            return false;
        }
        // Store source positions until lexical bindings are available.
        self.saved_receivers
            .entry(local)
            .or_default()
            .insert((byte(receiver), prototype));
        true
    }

    pub(super) fn alias_this(&mut self, receiver: JsThis) {
        if let Some(id) = receiver.class {
            self.invalid_classes.insert(id);
        }
    }

    pub(super) fn observe<'t>(&mut self, site: &Site<'_, 't, 's>, pending: &mut CallWrites<'t>) {
        let node = site.node;
        // Storing an object in a field or literal exposes it to later
        // indexing, iteration or destructuring. Visit each value once on
        // the cursor walk, regardless of how the container is consumed.
        if node.is_named()
            && let Some(parent) = site.ancestors.last()
        {
            let copy = match (parent.node.kind(), site.field) {
                ("array", _) => true,
                ("object", _) => node.kind() == "shorthand_property_identifier",
                (
                    "variable_declarator"
                    | "required_parameter"
                    | "optional_parameter"
                    | "field_definition"
                    | "public_field_definition"
                    | "pair",
                    "value",
                )
                | (
                    "assignment_expression"
                    | "augmented_assignment_expression"
                    | "assignment_pattern"
                    | "object_assignment_pattern",
                    "right",
                ) => true,
                _ => false,
            };
            if copy {
                self.alias(node, site.source, pending);
            }
        }
        match node.kind() {
            // These can change lexical lookup or expose and replace the
            // prototype of another instance without writing a named member.
            "with_statement" | "import_alias" | "internal_module" | "module" => {
                self.uncertain = true
            }
            "call_expression" => {
                let Some(callee) = node.child_by_field_name("function") else {
                    return;
                };
                match &site.source[javascript_ungroup(callee).byte_range()] {
                    "eval" => self.uncertain = true,
                    "import" | "require" => self.modules.namespace(site),
                    _ => {}
                }
            }
            "arguments"
                if site
                    .ancestors
                    .last()
                    .is_some_and(|parent| array_values(parent.node, site.source)) =>
            {
                for arg in node.named_children(&mut node.walk()) {
                    self.alias(arg, site.source, pending);
                }
            }
            // A fresh instance stored in a literal, field or more complex
            // initializer can expose its prototype too. A plain initializer
            // already has a binding, so wait for evidence of a copy.
            "new_expression"
                if pending.get(&node.id()).is_some_and(|writes| {
                    writes.iter().any(|w| matches!(w, JavascriptWrite::Alias))
                }) =>
            {
                if let Some((owner, _)) = constructor(node, site)
                    && !destination(site).is_some_and(|id| self.bindings.contains_key(&id))
                {
                    self.exposed.insert(owner.byte);
                }
            }
            "assignment_expression" | "assignment_pattern" | "for_in_statement" => {
                self.uncertain |= self.saved.pattern_installs_accessor(node, site.source);
            }
            // Destructuring copies the selected property. A shorthand is
            // its own key, including in a pattern with a default value.
            "pair_pattern" | "shorthand_property_identifier_pattern" => {
                let key = node.child_by_field_name("key").unwrap_or(node);
                let name = javascript_key(key, site.source).map(|n| &site.source[n.byte_range()]);
                match name {
                    Some("__proto__" | "constructor") => {
                        self.computed_target = true;
                        self.uncertain |= parameter_pattern(site);
                    }
                    // An unknown key could also save an accessor for later
                    // use on an entirely different receiver.
                    None => self.uncertain |= !scalar_key(key),
                    Some(name) => self.uncertain |= legacy_accessor(name),
                }
            }
            "member_expression" | "subscript_expression" => {
                self.observe_member(node, site.source);
                if matches!(
                    javascript_member_name(node, site.source),
                    None | Some("constructor")
                ) {
                    self.computed(site, pending);
                }
            }
            "method_signature" | "property_signature" | "index_signature"
                if node
                    .child_by_field_name("name")
                    .is_none_or(|n| n.kind() != "property_identifier") =>
            {
                if let [.., owner, body] = site.ancestors
                    && matches!(body.node.kind(), "class_body" | "interface_body")
                    && let Some(name) = owner.node.child_by_field_name("name")
                {
                    self.invalid_classes.insert(byte(name));
                }
            }
            // TypeScript's implements clause adds no base properties.
            "class_heritage"
                if !node
                    .named_children(&mut node.walk())
                    .all(|n| n.is_extra() || n.kind() == "implements_clause") =>
            {
                if let Some(id) = enclosing_class(site) {
                    self.invalid_classes.insert(id);
                }
            }
            "abstract_class_declaration" | "enum_declaration" => {
                if let Some(name) = field_text(node, "name", site.source) {
                    self.unsupported.insert(name);
                }
            }
            "identifier" | "type_identifier" | "property_identifier"
                if site.source[node.byte_range()].contains('\\') =>
            {
                self.uncertain = true
            }
            "import_specifier" | "import_clause" | "namespace_import" | "import_require_clause" => {
                self.modules.import(site)
            }
            "export_statement" | "import_statement" => self.modules.is_module = true,
            "interface_declaration" | "class_declaration" => {
                let Some(name) = node.child_by_field_name("name") else {
                    return;
                };
                self.modules.export(site, byte(name));
                if node.kind() == "interface_declaration" {
                    self.interfaces.insert(byte(name));
                    if has(node, "extends_type_clause") {
                        self.invalid_classes.insert(byte(name));
                    }
                }
                if has(node, "decorator")
                    || site.ancestors.last().is_some_and(|e| {
                        e.node.kind() == "export_statement" && has(e.node, "decorator")
                    })
                {
                    self.invalid_classes.insert(byte(name));
                }
            }
            // A constructor parameter property creates an own field.
            "required_parameter" | "optional_parameter"
                if has(node, "accessibility_modifier")
                    || has(node, "readonly")
                    || has(node, "override_modifier") =>
            {
                if let Some(id) = enclosing_class(site) {
                    if let Some(pattern) = node
                        .child_by_field_name("pattern")
                        .filter(|p| p.kind() == "identifier")
                    {
                        self.members
                            .insert((id, &site.source[pattern.byte_range()]), None);
                    } else {
                        self.invalid_classes.insert(id);
                    }
                }
            }
            "decorator" | "return_statement" => {
                if node.kind() == "return_statement" {
                    let Some(method) = site
                        .ancestors
                        .iter()
                        .rev()
                        .find(|e| function(e.node.kind()))
                    else {
                        return;
                    };
                    if method.node.kind() != "method_definition"
                        || method
                            .node
                            .child_by_field_name("name")
                            .and_then(|key| javascript_key(key, site.source))
                            .is_none_or(|name| &site.source[name.byte_range()] != "constructor")
                        || node
                            .named_children(&mut node.walk())
                            .all(|n| n.is_extra() || n.kind() == "this")
                    {
                        return;
                    }
                }
                if let Some(id) = enclosing_class(site) {
                    self.invalid_classes.insert(id);
                }
            }
            _ => {}
        }
    }

    // A branch in the receiver or key can select a prototype helper.
    // Include reads that save the helper for a later invocation.
    fn observe_member(&mut self, node: Node<'_>, source: &str) {
        let mut budget = JAVASCRIPT_CALL_BUDGET;
        let mut choices = JavascriptChoices::default();
        for _ in 0..JAVASCRIPT_CALL_BUDGET {
            match choices
                .method(node, source)
                .map(|n| &source[n.byte_range()])
            {
                Some("__proto__" | "getPrototypeOf" | "setPrototypeOf") => self.uncertain = true,
                Some("get") if let Some(object) = node.child_by_field_name("object") => {
                    let object = self.saved.owner(object, source, &mut choices, &mut budget);
                    let builtin =
                        self.saved
                            .helper_owner(object, source, &mut choices, &mut budget);
                    self.uncertain |= budget == 0 || matches!(builtin, Some(("Reflect", _)));
                }
                // An indirect prototype has no lexical class identity.
                Some("prototype")
                    if node.child_by_field_name("object").is_some_and(|o| {
                        !matches!(javascript_value(o).kind(), "identifier" | "this")
                    }) =>
                {
                    self.uncertain = true
                }
                _ => {}
            }
            if self.uncertain || !choices.advance() {
                return;
            }
        }
        self.uncertain = true;
    }

    // A write to item[key] affects the item. A write through item[key]
    // can reach a shared prototype. Keep plain reads like const n = a[i]
    // local unless the new binding is itself written through or copied.
    fn computed<'t>(&mut self, site: &Site<'_, 't, '_>, pending: &mut CallWrites<'t>) {
        let node = site.node;
        let writes = pending.remove(&node.id()).unwrap_or_default();
        let direct = matches!(
            site.javascript_write(),
            Some(JavascriptWrite::Members { .. })
        );
        if !direct && writes.is_empty() || node.child_by_field_name("index").is_some_and(scalar_key)
        {
            return;
        }
        if !direct
            && writes.iter().all(|w| matches!(w, JavascriptWrite::Alias))
            && let Some(id) = destination(site)
        {
            self.computed_copies.insert(id);
        } else {
            self.computed_target = true;
        }
        if let Some(object) = node.child_by_field_name("object") {
            self.alias(object, site.source, pending);
        }
    }

    // A copy can mutate the same object even through a conditional or an
    // identity call. Use the write walker rather than tracking later uses.
    fn alias<'t>(&mut self, value: Node<'t>, source: &str, pending: &mut CallWrites<'t>) {
        if self.uncertain {
            return;
        }
        if self.saved.escapes(value, source) {
            self.uncertain = true;
            return;
        }
        let Ok(targets) = javascript_write_targets(value, source, &mut 256) else {
            self.uncertain = true;
            return;
        };
        for (target, _) in targets {
            let writes = pending.entry(target.id()).or_default();
            if !matches!(writes.last(), Some(JavascriptWrite::Alias)) {
                writes.push(JavascriptWrite::Alias);
            }
        }
    }

    pub(super) fn finish(mut self, symbols: &mut Symbols, deadline: Instant) -> Result<(), Limit> {
        let scopes = Scopes::collect(symbols);
        if !scopes.is_empty() {
            symbols.js_methods.get_or_insert_default().scopes = scopes;
        }
        // An accessor copied into a container can be invoked on an
        // unrelated object via call, apply or bind. A plain slot copy
        // (e.g. dst[i] = src[i]) alone says nothing about other objects.
        if self.uncertain
            || self.saved.copied_accessor && self.explicit_receiver
            || self.members.is_empty() && self.modules.specifiers.is_empty()
        {
            return Ok(());
        }
        let mut writes = HashSet::new();
        // Follow writes back through saved results, including a result
        // used as the receiver of another call. Bound the total work even
        // for cyclic bindings and conditionals with many possible targets.
        let mut pending = self.writes;
        let mut remaining = MAX_WRITES - pending.len();
        let mut prototype_writes = HashSet::new();
        while let Some((pos, write)) = pending.pop() {
            let receiver = &symbols.names[pos];
            self.modules.write(&receiver.name);
            let Some(def) = symbols.js_binding(receiver, true) else {
                continue;
            };
            let id = symbols.names[def.pos as usize].byte;
            self.computed_target |= self.computed_copies.contains(&id);
            let key = match write {
                // The class write pass handles direct prototype writes,
                // but a saved result can also be the class itself.
                Write::Prototype(None) if !self.saved_receivers.contains_key(&id) => continue,
                Write::Prototype(Some("__proto__")) | Write::Direct(Some("__proto__")) => None,
                Write::Prototype(key) | Write::Direct(key) => key,
                Write::Copy => {
                    if let Some(binding) = self.bindings.get(&id) {
                        self.exposed.insert(binding.owner.byte);
                    }
                    None
                }
            };
            let through_prototype = matches!(write, Write::Prototype(_));
            let fresh = match key {
                Some(key) if through_prototype => prototype_writes.insert((id, key)),
                _ => writes.insert((id, key)),
            };
            if fresh && let Some(receivers) = self.saved_receivers.get(&id) {
                for &(at, prototype) in receivers {
                    if remaining == 0 {
                        return Ok(());
                    }
                    remaining -= 1;
                    if let Ok(pos) = symbols.names.binary_search_by_key(&at, |n| n.byte) {
                        let forwarded = match key {
                            None => Write::Copy,
                            Some(_) if prototype || through_prototype => Write::Prototype(key),
                            _ => Write::Direct(key),
                        };
                        pending.push((pos, forwarded));
                    }
                }
            }
        }
        // A loop variable or another copy can be the computed target.
        // Check each exposed receiver's owner once at its binding site.
        if self.computed_target {
            for at in self.exposed {
                // The constructor can itself be on the left of a write,
                // as in new C()[key].method = fn.
                if let Ok(pos) = symbols.names.binary_search_by_key(&at, |n| n.byte) {
                    let owner = &symbols.names[pos];
                    self.modules.write(&owner.name);
                    if let Some(class) = symbols.js_binding(owner, false) {
                        self.invalid_classes
                            .insert(symbols.names[class.pos as usize].byte);
                    }
                }
            }
        }
        let Some(written_imports) = self.modules.written_imports() else {
            return Ok(());
        };
        let imports = self.modules.imports(symbols);
        let valid = |id: u32, name: &Name| {
            let instance = JsThis {
                class: Some(id),
                is_static: false,
            };
            !writes.contains(&(id, None))
                && !writes.contains(&(id, Some("prototype")))
                && !prototype_writes.contains(&(id, name.as_ref()))
                && !self.invalid_classes.contains(&id)
                && (!self.interfaces.contains(&id) || self.modules.is_module)
                && !symbols.js_dynamic_methods.contains(&instance)
                && !symbols.js_writes.contains(&(instance, None))
                && !symbols
                    .js_writes
                    .contains(&(instance, Some("__proto__".into())))
                && !symbols.js_writes.contains(&(instance, Some(name.clone())))
        };
        let exports = self.modules.exports(
            symbols,
            &self.members,
            &self.interfaces,
            &self.unsupported,
            valid,
        );
        let mut methods = vec![];
        for (i, (pos, receiver)) in self.calls.into_iter().enumerate() {
            if i % 128 == 0 && Instant::now() >= deadline {
                return Err(Limit::Timeout);
            }
            let n = &symbols.names[pos];
            let key = Some(n.name.as_ref());
            let owner = match receiver {
                Receiver::New(owner) => owner,
                Receiver::Variable(at) => {
                    let Some(receiver) = symbols.js_name(at) else {
                        continue;
                    };
                    if self.unsupported.contains(receiver.name.as_ref()) {
                        continue;
                    }
                    let Some(def) = symbols.js_binding(receiver, false) else {
                        continue;
                    };
                    let id = symbols.names[def.pos as usize].byte;
                    let Some(binding) = self.bindings.get(&id) else {
                        continue;
                    };
                    if !binding.ready.contains(&at)
                        || writes.contains(&(id, None))
                        || writes.contains(&(id, key))
                    {
                        continue;
                    }
                    binding.owner
                }
            };
            let Some(name) = symbols.js_name(owner.byte) else {
                continue;
            };
            if self.unsupported.contains(name.name.as_ref()) {
                continue;
            }
            if let Some(&(slot, type_only)) = imports.get(name.name.as_ref()) {
                let constructor = owner.function.is_some();
                if !(symbols.has_js_binding(name) || type_only && constructor) {
                    methods.push((n.byte, Target::Import { slot, constructor }));
                }
                continue;
            }
            let Some(def) = symbols.js_binding(name, false) else {
                continue;
            };
            let class = symbols.names[def.pos as usize].byte;
            if owner.function.is_some_and(|start| {
                self.interfaces.contains(&class) || class > owner.byte && def.scope.start >= start
            }) {
                continue;
            }
            if let Some(&Some(slot)) = self.members.get(&(class, &n.name))
                && valid(class, &n.name)
            {
                methods.push((n.byte, Target::Local(slot)));
            }
        }
        if !methods.is_empty() || !exports.is_empty() {
            let facts = symbols.js_methods.get_or_insert_default();
            facts.calls = methods.into();
            facts.exports = exports;
            facts.written_imports = written_imports;
        }
        Ok(())
    }
}

//! Collect saved write helpers during the import query, before the cursor
//! visits calls. A closure can call a helper above the line that saves it.
//! These names can only rule out a jump. They never supply a destination.
use super::*;

type Writer = (JavascriptMutator, bool);

struct Local {
    scope: std::ops::Range<u32>,
    // An unknown subscript read may be a legacy accessor. It needs an
    // explicit receiver to perform a write through the saved function.
    writer: Option<Writer>,
}

#[derive(Default)]
pub(super) struct SavedWriters<'s> {
    locals: HashMap<&'s str, Vec<Local>>,
    // Reads accounted for by the local above or by an object pattern.
    sources: HashSet<(usize, usize)>,
    // Unknown reads tracked as locals still need the more specific
    // checks for built-ins, bound functions and escaped literal keys.
    computed_sources: HashSet<(usize, usize)>,
    pub(super) copied_accessor: bool,
    uncertain: bool,
}

// A choice inside a global qualifier may select either built-in. Leave
// such a save to escapes(), which checks every alternative.
fn builtin<'s>(node: Node<'_>, source: &'s str) -> Option<&'s str> {
    let mut choices = JavascriptChoices::default();
    let name = choices.builtin(node, source)?;
    (!choices.advance()).then_some(name)
}

// A classic script can refer to the global object as this. Arrows
// and computed keys inherit this, while methods and fields bind it.
fn global_this(mut child: Node<'_>) -> bool {
    while let Some(parent) = child.parent() {
        match parent.kind() {
            "method_definition"
            | "field_definition"
            | "public_field_definition"
            | "class_static_block"
                if child.kind() != "computed_property_name" =>
            {
                return false;
            }
            "arrow_function" | "method_definition" => {}
            k if function(k) => break,
            _ => {}
        }
        child = parent;
    }
    true
}

impl<'s> SavedWriters<'s> {
    fn record(&mut self, decl: Node<'_>, local: &'s str, writer: Option<Writer>) {
        // A helper with the name of a built-in could mask the normal
        // interpretation of that built-in. Do not replace it in the decoder.
        if matches!(local, "Object" | "Reflect") || local.len() > 512 {
            self.uncertain = true;
            return;
        }
        // A later assignment can write a binding in an enclosing scope.
        let mut scope = if decl.kind() == "variable_declarator" {
            let ancestors = std::iter::successors(decl.parent(), |n| n.parent());
            javascript_scope(decl, ancestors.take(256)).unwrap_or(0..u32::MAX)
        } else {
            0..u32::MAX
        };
        // Captures arrive in source order, so only the last ranges can
        // overlap this one. Keep unrelated functions with the same local
        // name separate, even in files with thousands of declarations.
        let locals = self.locals.entry(local).or_default();
        while locals
            .last()
            .is_some_and(|prev| prev.scope.end > scope.start)
        {
            let prev = locals.pop().unwrap();
            self.uncertain |= prev.writer != writer;
            scope = prev.scope.start.min(scope.start)..prev.scope.end.max(scope.end);
        }
        locals.push(Local { scope, writer });
    }

    fn pattern(&mut self, decl: Node<'_>, pattern: Node<'_>, value: Node<'_>, source: &'s str) {
        let mut budget = JAVASCRIPT_CALL_BUDGET;
        let mut choices = JavascriptChoices::default();
        // A conditional can supply Object.prototype on either branch.
        // Other ambiguous namespaces remain subject to escapes().
        let (owner, builtin) = loop {
            let owner = self.owner(value, source, &mut choices, &mut budget);
            let prototype = self.inherits_value_of(owner, source, &mut choices, &mut budget);
            if budget == 0 {
                self.uncertain = true;
                return;
            }
            budget -= 1;
            if prototype {
                break (owner, "Object.prototype");
            }
            if choices.advance() {
                continue;
            }
            if !choices.path.is_empty() {
                return;
            }
            let Some(name) = builtin(owner, source) else {
                return;
            };
            break (owner, name);
        };
        let global = matches!(builtin, "globalThis" | "global" | "self" | "window");
        if matches!(builtin, "Object" | "Reflect" | "Object.prototype") {
            self.sources.insert((value.id(), owner.id()));
        } else if !global {
            return;
        }
        for entry in pattern.named_children(&mut pattern.walk()) {
            let key = entry
                .child_by_field_name("key")
                .or_else(|| entry.child_by_field_name("left"))
                .unwrap_or(entry);
            let Some(name) = javascript_key(key, source) else {
                continue;
            };
            let name = &source[name.byte_range()];
            self.uncertain |= if global {
                matches!(name, "Object" | "Reflect")
            } else {
                // As with a direct member read, a prototype can escape
                // through another instance of the same class.
                matches!(name, "getPrototypeOf" | "setPrototypeOf")
                    || builtin == "Reflect" && name == "get"
            };
            if let Some(writer) = javascript_writer(builtin, name) {
                let local = entry.child_by_field_name("value").unwrap_or(entry);
                let local = local.child_by_field_name("left").unwrap_or(local);
                if matches!(
                    local.kind(),
                    "identifier" | "shorthand_property_identifier_pattern"
                ) {
                    self.record(decl, &source[local.byte_range()], Some(writer));
                } else {
                    self.uncertain = true;
                }
            }
        }
    }

    pub(super) fn save(&mut self, decl: Node<'_>, source: &'s str) {
        let (name, value) = if decl.kind() == "variable_declarator" {
            ("name", "value")
        } else if !javascript_object_fields(decl).is_empty() {
            ("left", "right")
        } else {
            return;
        };
        let Some(pattern) = decl.child_by_field_name(name).map(javascript_ungroup) else {
            return;
        };
        let Some(value) = decl.child_by_field_name(value).map(javascript_value) else {
            return;
        };
        match pattern.kind() {
            "object_pattern" => return self.pattern(decl, pattern, value, source),
            "identifier" => {}
            _ => return,
        }
        let mut choices = JavascriptChoices::default();
        let local = &source[pattern.byte_range()];
        // A fallback may supply the helper. Keep the copied expression
        // together with its leaf: "const b = (a = Object.assign)" also
        // saves it in a, outside the declaration handled here.
        let mut budget = JAVASCRIPT_CALL_BUDGET;
        while budget > 0 {
            budget -= 1;
            let node = self.returned_value(value, source, &mut choices, &mut budget);
            if let Some(writer) = self.writer(node, source, &mut choices, &mut budget) {
                self.record(decl, local, Some(writer));
                if matches!(
                    writer.0,
                    JavascriptMutator::ReceiverIdentity { computed: true }
                ) {
                    self.computed_sources.insert((value.id(), node.id()));
                }
                self.sources.insert((value.id(), node.id()));
            } else if self.possible_accessor(node, source) {
                self.record(decl, local, None);
                self.computed_sources.insert((value.id(), node.id()));
            }
            if !choices.advance() {
                return;
            }
        }
        self.uncertain = true;
    }

    fn find(&self, node: Node<'_>, source: &str) -> Option<&Local> {
        if self.locals.is_empty()
            || !matches!(node.kind(), "identifier" | "shorthand_property_identifier")
        {
            return None;
        }
        let locals = self.locals.get(&source[node.byte_range()])?;
        let pos = node.start_byte() as u32;
        let local = locals.get(locals.partition_point(|l| l.scope.end <= pos))?;
        (local.scope.start <= pos).then_some(local)
    }

    pub(super) fn get(&self, node: Node<'_>, source: &str) -> Option<Writer> {
        self.find(node, source)?.writer
    }

    pub(super) fn computed(&self, node: Node<'_>, source: &str) -> bool {
        self.find(node, source).is_some_and(|l| {
            matches!(
                l.writer,
                None | Some((JavascriptMutator::ReceiverIdentity { computed: true }, _))
            )
        })
    }

    pub(super) fn possible_accessor(&self, node: Node<'_>, source: &str) -> bool {
        self.direct_accessor(node, source) || self.projected_accessor(node, source)
    }

    fn direct_accessor(&self, node: Node<'_>, source: &str) -> bool {
        self.computed(node, source)
            || node
                .child_by_field_name("index")
                .is_some_and(|key| !methods::scalar_key(key))
                && javascript_member_name(node, source).is_none()
    }

    // Reading a slot can expose any computed accessor inside the
    // immediate literal or builder. Do not follow saved containers.
    fn projected_accessor(&self, mut node: Node<'_>, source: &str) -> bool {
        // A slot can also be read by a method on the literal, e.g.
        // [item[key]].at(0). Only inspect the receiver, not callbacks.
        if let Some(callee) = node.child_by_field_name("function") {
            node = javascript_value(callee);
        }
        while let Some(object) = node.child_by_field_name("object") {
            node = javascript_value(object);
            if matches!(
                node.kind(),
                "array" | "object" | "call_expression" | "new_expression"
            ) || !javascript_object_fields(node).is_empty()
            {
                return self.contains_accessor(node, source);
            }
        }
        false
    }

    pub(super) fn inherits_value_of(
        &self,
        node: Node<'_>,
        source: &str,
        choices: &mut JavascriptChoices,
        budget: &mut usize,
    ) -> bool {
        // Array literals, empty objects and these standard prototypes expose
        // Object.prototype.valueOf. A user-defined method can return anything.
        if node.kind() == "array"
            || node.kind() == "object"
                && node.named_children(&mut node.walk()).all(|n| n.is_extra())
        {
            return true;
        }
        let Some(parent) = node.child_by_field_name("object") else {
            return false;
        };
        if let Some(key) = choices.method(node, source) {
            if &source[key.byte_range()] != "prototype" {
                return false;
            }
        } else if node
            .child_by_field_name("index")
            .is_some_and(methods::scalar_key)
        {
            return false;
        }
        let parent = self.owner(parent, source, choices, budget);
        matches!(
            self.helper_owner(parent, source, choices, budget),
            Some(("Object" | "Function" | "Array", _))
        )
    }

    fn writer(
        &self,
        node: Node<'_>,
        source: &str,
        choices: &mut JavascriptChoices,
        budget: &mut usize,
    ) -> Option<Writer> {
        self.get(node, source).or_else(|| {
            let object = self.owner(node.child_by_field_name("object")?, source, choices, budget);
            let method = javascript_member_name(node, source);
            let key = choices.method(node, source);
            // Keep unknown prototype reads on the escape path: a saved
            // Function.prototype[key] can also be call, apply or bind.
            let computed = key.is_none()
                && matches!(object.kind(), "object" | "array")
                && self.direct_accessor(node, source);
            if (computed || key.is_some_and(|n| &source[n.byte_range()] == "valueOf"))
                && self.inherits_value_of(object, source, choices, budget)
            {
                return Some((JavascriptMutator::ReceiverIdentity { computed }, true));
            }
            javascript_writer(builtin(object, source)?, method?)
        })
    }

    // A chain of ordinary computed calls cannot start returning helpers
    // halfway through. Walk to its root without using one owner frame per
    // subscript. Each call is still visited separately for its own writes.
    fn opaque_chain(&self, mut call: Node<'_>, source: &str) -> bool {
        for _ in 0..JAVASCRIPT_CALL_BUDGET {
            let Some(function) = call.child_by_field_name("function") else {
                return false;
            };
            let function = javascript_value(function);
            if function.kind() == "identifier" {
                return &source[function.byte_range()] != "Object"
                    && self.get(function, source).is_none();
            }
            if function.kind() != "subscript_expression" {
                return false;
            }
            let Some(object) = function.child_by_field_name("object") else {
                return false;
            };
            call = javascript_value(object);
            match call.kind() {
                "string" | "number" | "template_string" | "array" | "object" => return true,
                "identifier" => {
                    return !matches!(
                        &source[call.byte_range()],
                        "Object" | "Reflect" | "globalThis" | "window" | "self" | "global"
                    ) && self.find(call, source).is_none();
                }
                "call_expression" => {}
                _ => return false,
            }
        }
        false
    }

    // Decoding a method owner can in turn decode another call. Bound
    // that stack separately from the work shared by all alternatives.
    pub(super) fn owner<'t>(
        &self,
        node: Node<'t>,
        source: &str,
        choices: &mut JavascriptChoices,
        budget: &mut usize,
    ) -> Node<'t> {
        let node = choices.value(node);
        if !matches!(node.kind(), "call_expression" | "new_expression") {
            return node;
        }
        // A computed call checks its receiver as both a global qualifier
        // and a method owner. An opaque result stays opaque on this path.
        // Avoid decoding the entire inner call chain a second time.
        if choices.opaque_owner == Some(node.id()) || self.opaque_chain(node, source) {
            return node;
        }
        if choices.owner_depth == 16 {
            *budget = 0;
            return node;
        }
        choices.owner_depth += 1;
        let owner = self.returned_value(node, source, choices, budget);
        choices.owner_depth -= 1;
        choices.opaque_owner = (owner == node).then_some(node.id());
        owner
    }

    // A dynamic global property may be either namespace. Replay both
    // interpretations for writes, without creating declarations for them.
    pub(super) fn helper_owner<'a>(
        &self,
        object: Node<'_>,
        source: &'a str,
        choices: &mut JavascriptChoices,
        budget: &mut usize,
    ) -> Option<(&'a str, bool)> {
        if object.kind() == "identifier" {
            return Some((&source[object.byte_range()], false));
        }
        let name = choices
            .method(object, source)
            .map(|key| &source[key.byte_range()]);
        if !matches!(name, Some("Object" | "Reflect") | None) {
            return None;
        }
        // A global can name itself again, including through an unknown
        // key. Only the original literal qualifiers prove a declaration.
        let mut raw = choices.value(object.child_by_field_name("object")?);
        let mut indirect = false;
        loop {
            let qualifier = self.owner(raw, source, choices, budget);
            indirect |= raw != qualifier;
            match &source[qualifier.byte_range()] {
                "globalThis" | "window" | "global" | "self" => break,
                "this" if global_this(qualifier) => {
                    indirect = true;
                    break;
                }
                _ => {}
            }
            let parent = qualifier.child_by_field_name("object")?;
            if let Some(key) = choices.method(qualifier, source) {
                if !matches!(
                    &source[key.byte_range()],
                    "globalThis" | "window" | "global" | "self"
                ) {
                    return None;
                }
            } else if qualifier
                .child_by_field_name("index")
                .is_some_and(methods::scalar_key)
            {
                return None;
            }
            indirect = true;
            raw = choices.value(parent);
        }
        if let Some(name) = name {
            return Some((name, indirect));
        }
        (!object
            .child_by_field_name("index")
            .is_some_and(methods::scalar_key))
        .then(|| (["Object", "Reflect"][choices.pick(2)], true))
    }

    // A call building a source or descriptor can copy fields from any
    // of its inputs. Reducing it to the returned target loses those
    // fields. Look for possible accessors before unwrapping the call,
    // without trying to evaluate a builder or its callbacks.
    fn contains_accessor(&self, value: Node<'_>, source: &str) -> bool {
        let mut pending = vec![value];
        for _ in 0..JAVASCRIPT_CALL_BUDGET {
            let Some(node) = pending.pop() else {
                return false;
            };
            if self.direct_accessor(node, source) {
                return true;
            }
            if !function(node.kind()) {
                if pending.len() + node.named_child_count() > JAVASCRIPT_CALL_BUDGET {
                    return true;
                }
                pending.extend(node.named_children(&mut node.walk()));
            }
        }
        !pending.is_empty()
    }

    // A pattern or loop can install a function on its receiver without
    // an explicit call/apply/bind. Only visit assignment targets, never
    // property keys or default expressions. The latter are separate stores.
    pub(super) fn pattern_installs_accessor(&self, store: Node<'_>, source: &str) -> bool {
        let Some(left) = store.child_by_field_name("left") else {
            return false;
        };
        let left = javascript_ungroup(left);
        if store.kind() == "for_in_statement" {
            if store.child_by_field_name("kind").is_some()
                || field_text(store, "operator", source) != Some("of")
            {
                return false;
            }
        } else if !matches!(left.kind(), "array_pattern" | "object_pattern") {
            return false;
        }
        let mut pending = vec![left];
        for _ in 0..JAVASCRIPT_CALL_BUDGET {
            let Some(target) = pending.pop() else {
                return false;
            };
            let target = javascript_ungroup(target);
            match target.kind() {
                "member_expression" | "subscript_expression" => {
                    return store
                        .child_by_field_name("right")
                        .is_some_and(|value| self.contains_accessor(value, source));
                }
                "pair_pattern" => pending.extend(target.child_by_field_name("value")),
                "assignment_pattern" => pending.extend(target.child_by_field_name("left")),
                "array_pattern" | "object_pattern" | "rest_pattern" => {
                    if pending.len() + target.named_child_count() > JAVASCRIPT_CALL_BUDGET {
                        return true;
                    }
                    pending.extend(target.named_children(&mut target.walk()));
                }
                _ => {}
            }
        }
        !pending.is_empty()
    }

    // A writer can install a method directly on its target. Inspect
    // literal sources and descriptors, including shorthand properties.
    pub(super) fn installs_accessor(&self, call: &JavascriptCall<'_>, source: &str) -> bool {
        use JavascriptMutator::*;
        let args = &call.args.values;
        // A spread can be empty or fill any number of slots. Count only
        // visible arguments for the earliest position of each value.
        let (slot, depth) = match call.mutator {
            Assign => (1, 1),     // All sources after the target.
            Properties => (1, 2), // Descriptor map.
            Keyed => (2, 1),      // Descriptor.
            Set => (2, 0),        // Value itself.
            _ => return false,
        };
        let mut pending = Vec::new();
        let mut visible = 0;
        for (position, &arg) in args.iter().enumerate() {
            if arg.kind() == "spread_element" {
                continue;
            }
            if visible >= slot || position > visible {
                pending.push((arg, depth));
            }
            visible += 1;
            if visible > slot && !matches!(call.mutator, Assign) {
                break;
            }
        }
        while let Some((value, depth)) = pending.pop() {
            // Inspect each value independently. Choices in different
            // properties must not multiply the number of call replays.
            let mut choices = JavascriptChoices::default();
            let mut budget = JAVASCRIPT_CALL_BUDGET;
            loop {
                let node = choices.value(value);
                if depth > 0
                    && matches!(node.kind(), "call_expression" | "new_expression")
                    && self.contains_accessor(node, source)
                {
                    return true;
                }
                let node = self.returned_value(node, source, &mut choices, &mut budget);
                if budget == 0
                    || self.projected_accessor(node, source)
                    || depth == 0 && self.direct_accessor(node, source)
                {
                    return true;
                }
                budget -= 1;
                if depth > 0 && node.kind() == "object" {
                    for entry in node.named_children(&mut node.walk()) {
                        match entry.kind() {
                            "pair" => {
                                let Some(field) = entry.child_by_field_name("value") else {
                                    continue;
                                };
                                // A descriptor can inherit its value from a prototype.
                                if let Some(key) = entry.child_by_field_name("key")
                                    && javascript_key(key, source)
                                        .is_none_or(|n| &source[n.byte_range()] == "__proto__")
                                    && self.contains_accessor(field, source)
                                {
                                    return true;
                                }
                                pending.push((field, depth - 1));
                            }
                            "shorthand_property_identifier" => pending.push((entry, depth - 1)),
                            "spread_element" => pending.extend(
                                entry
                                    .named_children(&mut entry.walk())
                                    .find(|n| !n.is_extra())
                                    .map(|v| (v, depth)),
                            ),
                            _ => {}
                        }
                    }
                }
                if !choices.advance() {
                    break;
                }
            }
        }
        false
    }

    // A helper can itself be the object returned by freeze, Object,
    // assign, etc. Use the normal call decoder for their argument slots,
    // including saved helpers, explicit receivers, spreads and apply.
    fn returned_value<'t>(
        &self,
        value: Node<'t>,
        source: &str,
        choices: &mut JavascriptChoices,
        budget: &mut usize,
    ) -> Node<'t> {
        let mut node = choices.value(value);
        while matches!(node.kind(), "call_expression" | "new_expression")
            && let Some(invocation) = Invocation::new(node, source, choices, self)
            && let Some(call) = invocation.peel(source, choices, budget, self)
            && call.returns_target
            && let (Some(target), _) = javascript_slot(&call.args.values, 0, choices)
        {
            node = choices.value(target);
        }
        node
    }

    // A saved accessor can change an entirely different receiver, as can
    // a writer copied again or bound to arguments. Check all alternatives
    // of both the saved value and a bound function, within the call limit.
    pub(super) fn escapes(&mut self, value: Node<'_>, source: &str) -> bool {
        if self.uncertain {
            return true;
        }
        let expression = value;
        let value = javascript_value(expression);
        let mut choices = JavascriptChoices::default();
        let mut budget = JAVASCRIPT_CALL_BUDGET;
        loop {
            let mut node = self.returned_value(value, source, &mut choices, &mut budget);
            let mut bound = false;
            while node.kind() == "call_expression"
                && let Some(callee) = node.child_by_field_name("function")
            {
                let callee = choices.value(callee);
                if !choices.method(callee, source).map_or_else(
                    || self.possible_accessor(callee, source),
                    |n| &source[n.byte_range()] == "bind",
                ) {
                    break;
                }
                let Some(object) = callee.child_by_field_name("object") else {
                    break;
                };
                if budget == 0 {
                    return true;
                }
                budget -= 1;
                bound = true;
                let target = self.returned_value(object, source, &mut choices, &mut budget);
                // In Function.prototype.call.bind(f) it is f, the first
                // argument, that will be invoked by the saved function.
                if matches!(
                    javascript_member_name(target, source),
                    Some("call" | "apply" | "bind")
                ) && let Some(receiver) =
                    node.child_by_field_name("arguments").and_then(|args| {
                        args.named_children(&mut args.walk())
                            .find(|n| !n.is_extra())
                    })
                    && self.escaped_value(
                        self.returned_value(receiver, source, &mut choices, &mut budget),
                        source,
                        true,
                        &mut choices,
                        &mut budget,
                    )
                {
                    return true;
                }
                node = target;
            }
            let tracked = self.sources.contains(&(value.id(), node.id()));
            if self.possible_accessor(node, source)
                && !self.computed_sources.contains(&(value.id(), node.id()))
            {
                // A named store can install the accessor directly on the
                // instance. A dynamic slot already blocks all its methods.
                if expression.parent().is_some_and(|p| {
                    matches!(p.kind(), "field_definition" | "public_field_definition")
                        || p.child_by_field_name("left").is_some_and(|left| {
                            javascript_member_name(javascript_ungroup(left), source).is_some()
                        })
                }) {
                    return true;
                }
                self.copied_accessor = true;
            }
            if !tracked && self.escaped_value(node, source, bound, &mut choices, &mut budget)
                || budget == 0
            {
                return true;
            }
            budget -= 1;
            if !choices.advance() {
                return false;
            }
        }
    }

    fn escaped_value(
        &self,
        node: Node<'_>,
        source: &str,
        bound: bool,
        choices: &mut JavascriptChoices,
        budget: &mut usize,
    ) -> bool {
        if self.get(node, source).is_some()
            || bound && self.computed(node, source)
            || matches!(
                self.helper_owner(node, source, choices, budget),
                Some(("Object" | "Reflect", _))
            )
        {
            return true;
        }
        let Some(object) = node.child_by_field_name("object") else {
            return false;
        };
        let object = self.owner(object, source, choices, budget);
        let builtin = self
            .helper_owner(object, source, choices, budget)
            .map(|(name, _)| name);
        if let Some(method) = choices.method(node, source) {
            let method = &source[method.byte_range()];
            return methods::legacy_accessor(method)
                || method == "valueOf" && self.inherits_value_of(object, source, choices, budget)
                || builtin.is_some_and(|b| javascript_writer(b, method).is_some())
                || matches!(method, "bind" | "call" | "apply")
                    && (self.writer(object, source, choices, budget).is_some()
                        || self.computed(object, source)
                        || javascript_member_name(object, source)
                            .is_some_and(methods::legacy_accessor));
        }
        node.child_by_field_name("index").is_some_and(|key| {
            !methods::scalar_key(key)
                && (bound
                    || matches!(builtin, Some("Object" | "Reflect"))
                    || javascript_member_name(object, source) == Some("prototype")
                    || matches!(javascript_value(key).kind(), "string" | "template_string")
                        && source[key.byte_range()].contains('\\'))
        })
    }
}

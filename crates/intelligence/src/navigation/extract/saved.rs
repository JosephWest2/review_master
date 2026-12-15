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
    uncertain: bool,
}

// A choice inside a global qualifier may select either built-in. Leave
// such a save to escapes(), which checks every alternative.
fn builtin<'s>(node: Node<'_>, source: &'s str) -> Option<&'s str> {
    let mut choices = JavascriptChoices::default();
    let name = choices.builtin(node, source)?;
    (!choices.advance()).then_some(name)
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
        let Some(builtin) = builtin(value, source) else {
            return;
        };
        let global = matches!(builtin, "globalThis" | "global" | "self" | "window");
        if matches!(builtin, "Object" | "Reflect") {
            self.sources.insert((value.id(), value.id()));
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
        for _ in 0..JAVASCRIPT_CALL_BUDGET {
            let node = choices.value(value);
            if let Some(writer) = self.writer(node, source) {
                self.record(decl, local, Some(writer));
                self.sources.insert((value.id(), node.id()));
            } else if self.computed(node, source)
                || node
                    .child_by_field_name("index")
                    .is_some_and(|key| !methods::scalar_key(key))
                    && javascript_member_name(node, source).is_none()
            {
                self.record(decl, local, None);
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
        self.find(node, source).is_some_and(|l| l.writer.is_none())
    }

    fn writer(&self, node: Node<'_>, source: &str) -> Option<Writer> {
        self.get(node, source).or_else(|| {
            let object = javascript_value(node.child_by_field_name("object")?);
            javascript_writer(
                builtin(object, source)?,
                javascript_member_name(node, source)?,
            )
        })
    }

    // A saved accessor can change an entirely different receiver, as can
    // a writer copied again or bound to arguments. Check all alternatives
    // of both the saved value and a bound function, within the call limit.
    pub(super) fn escapes(&self, value: Node<'_>, source: &str) -> bool {
        if self.uncertain {
            return true;
        }
        let mut choices = JavascriptChoices::default();
        let mut budget = JAVASCRIPT_CALL_BUDGET;
        loop {
            let mut node = choices.value(value);
            let mut bound = false;
            while node.kind() == "call_expression"
                && let Some(callee) = node.child_by_field_name("function")
            {
                let callee = choices.value(callee);
                if choices
                    .method(callee, source)
                    .is_none_or(|n| &source[n.byte_range()] != "bind")
                {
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
                let target = choices.value(object);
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
                    && self.escaped_value(choices.value(receiver), source, true, &mut choices)
                {
                    return true;
                }
                node = target;
            }
            if budget == 0
                || !self.sources.contains(&(value.id(), node.id()))
                    && self.escaped_value(node, source, bound, &mut choices)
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
    ) -> bool {
        if self.get(node, source).is_some()
            || bound && self.computed(node, source)
            || matches!(choices.builtin(node, source), Some("Object" | "Reflect"))
        {
            return true;
        }
        let Some(object) = node.child_by_field_name("object") else {
            return false;
        };
        let object = choices.value(object);
        let builtin = choices.builtin(object, source);
        if let Some(method) = choices.method(node, source) {
            let method = &source[method.byte_range()];
            return methods::legacy_accessor(method)
                || builtin.is_some_and(|b| javascript_writer(b, method).is_some())
                || matches!(method, "bind" | "call" | "apply")
                    && (self.writer(object, source).is_some()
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

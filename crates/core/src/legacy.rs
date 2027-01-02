//! Older stores and settings included a verdict on each choice. Typed choices
//! ignore that field when read. The raw JSON below also crosses version
//! boundaries. Only touch known choice locations, never free-form data.
use serde::{Deserialize, Deserializer};
use serde_json::Value;

fn choice(value: &mut Value) {
    if let Some(fields) = value.as_object_mut()
        && fields.get("go_ahead").is_some_and(Value::is_boolean)
    {
        fields.remove("go_ahead");
    }
}

fn options(record: &mut Value) {
    if let Some(items) = record.get_mut("options").and_then(Value::as_array_mut) {
        items.iter_mut().for_each(choice);
    }
}

pub(crate) fn submission(tool: &str, input: &mut Value) {
    match tool {
        // A default-mode submission is stored as [submission, "default"].
        "submit_review" if input.is_array() => {
            if let Some(request) = input.get_mut(0) {
                options(request);
            }
        }
        "submit_review" | "submit_revision" => options(input),
        _ => {}
    }
}

pub(crate) fn answer(data: &mut Value) {
    if let Some(option) = data.get_mut("option") {
        choice(option);
    }
}

/// Read an existing user or repository option set without rewriting its file.
pub fn normalize_saved_option_set(key: &str, setting: &mut Value) {
    if key.starts_with("options.sets.") {
        options(setting);
    }
}

pub(crate) fn settings(data: &mut Value) {
    if let Some(changes) = data.get_mut("changes").and_then(Value::as_array_mut) {
        for change in changes {
            if change["key"]
                .as_str()
                .is_some_and(|key| key.starts_with("options.sets."))
            {
                for name in ["old", "new", "before", "after"] {
                    if let Some(set) = change.get_mut(name) {
                        options(set);
                    }
                }
            }
        }
    }
}

pub(crate) fn rules<'de, D: Deserializer<'de>>(d: D) -> Result<Value, D::Error> {
    let mut rules = Value::deserialize(d)?;
    if let Some(changes) = rules.get_mut("differences").and_then(Value::as_object_mut) {
        for (key, change) in changes {
            for name in ["default", "repository", "value"] {
                if let Some(set) = change.get_mut(name) {
                    normalize_saved_option_set(key, set);
                }
            }
        }
    }
    Ok(rules)
}

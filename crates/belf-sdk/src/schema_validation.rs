use regex::Regex;
use serde_json::Value;

pub(crate) fn validate(schema: &Value, instance: &Value) -> Vec<String> {
    let mut violations = Vec::new();
    validate_node(schema, schema, instance, "$", &mut violations);
    violations
}

fn validate_node(
    root: &Value,
    schema: &Value,
    instance: &Value,
    path: &str,
    violations: &mut Vec<String>,
) {
    if schema == &Value::Bool(false) {
        violations.push(format!("{path}: field is forbidden for this variant"));
        return;
    }
    if let Some(reference) = schema.get("$ref").and_then(Value::as_str) {
        let Some(pointer) = reference.strip_prefix('#') else {
            violations.push(format!(
                "{path}: external schema references are unsupported"
            ));
            return;
        };
        let Some(target) = root.pointer(pointer) else {
            violations.push(format!("{path}: schema reference `{reference}` is missing"));
            return;
        };
        validate_node(root, target, instance, path, violations);
        return;
    }

    if let Some(alternatives) = schema.get("oneOf").and_then(Value::as_array) {
        let matches = alternatives
            .iter()
            .filter(|alternative| {
                let mut errors = Vec::new();
                validate_node(root, alternative, instance, path, &mut errors);
                errors.is_empty()
            })
            .count();
        if matches != 1 {
            violations.push(format!("{path}: expected exactly one schema alternative"));
        }
    }

    if let Some(all) = schema.get("allOf").and_then(Value::as_array) {
        for alternative in all {
            validate_node(root, alternative, instance, path, violations);
        }
    }

    if let Some(expected) = schema.get("const")
        && expected != instance
    {
        violations.push(format!("{path}: value must equal {expected}"));
    }
    if let Some(values) = schema.get("enum").and_then(Value::as_array)
        && !values.contains(instance)
    {
        violations.push(format!("{path}: value is not in the allowed enum"));
    }

    if let Some(expected_type) = schema.get("type").and_then(Value::as_str)
        && !matches_type(expected_type, instance)
    {
        violations.push(format!("{path}: expected {expected_type}"));
        return;
    }

    if let Some(value) = instance.as_str() {
        if let Some(minimum) = schema.get("minLength").and_then(Value::as_u64)
            && value.chars().count() < minimum as usize
        {
            violations.push(format!("{path}: string is shorter than {minimum}"));
        }
        if let Some(pattern) = schema.get("pattern").and_then(Value::as_str) {
            match Regex::new(pattern) {
                Ok(pattern) if !pattern.is_match(value) => {
                    violations.push(format!(
                        "{path}: value does not match `{}`",
                        pattern.as_str()
                    ));
                }
                Err(_) => violations.push(format!("{path}: bundled schema pattern is invalid")),
                _ => {}
            }
        }
    }

    if let Some(object) = instance.as_object() {
        if let Some(minimum) = schema.get("minProperties").and_then(Value::as_u64)
            && object.len() < minimum as usize
        {
            violations.push(format!(
                "{path}: object has fewer than {minimum} properties"
            ));
        }
        if let Some(required) = schema.get("required").and_then(Value::as_array) {
            for name in required.iter().filter_map(Value::as_str) {
                if !object.contains_key(name) {
                    violations.push(format!(
                        "{}: required property is missing",
                        child(path, name)
                    ));
                }
            }
        }
        let properties = schema.get("properties").and_then(Value::as_object);
        for (name, value) in object {
            if let Some(property_schema) = properties.and_then(|items| items.get(name)) {
                validate_node(root, property_schema, value, &child(path, name), violations);
                continue;
            }
            match schema.get("additionalProperties") {
                Some(Value::Bool(false)) => violations.push(format!(
                    "{}: additional property is forbidden",
                    child(path, name)
                )),
                Some(additional @ Value::Object(_)) => {
                    validate_node(root, additional, value, &child(path, name), violations);
                }
                _ => {}
            }
        }
    }

    if let Some(items) = instance.as_array() {
        if let Some(minimum) = schema.get("minItems").and_then(Value::as_u64)
            && items.len() < minimum as usize
        {
            violations.push(format!("{path}: array has fewer than {minimum} items"));
        }
        if let Some(maximum) = schema.get("maxItems").and_then(Value::as_u64)
            && items.len() > maximum as usize
        {
            violations.push(format!("{path}: array has more than {maximum} items"));
        }
        if schema.get("uniqueItems").and_then(Value::as_bool) == Some(true) {
            let has_duplicate = items
                .iter()
                .enumerate()
                .any(|(index, item)| items[..index].contains(item));
            if has_duplicate {
                violations.push(format!("{path}: array items must be unique"));
            }
        }

        let prefix = schema
            .get("prefixItems")
            .and_then(Value::as_array)
            .map_or(&[][..], Vec::as_slice);
        for (index, item_schema) in prefix.iter().enumerate() {
            if let Some(item) = items.get(index) {
                validate_node(
                    root,
                    item_schema,
                    item,
                    &format!("{path}[{index}]"),
                    violations,
                );
            }
        }
        if let Some(item_schema) = schema.get("items") {
            for (index, item) in items.iter().enumerate().skip(prefix.len()) {
                validate_node(
                    root,
                    item_schema,
                    item,
                    &format!("{path}[{index}]"),
                    violations,
                );
            }
        }
    }
}

fn matches_type(expected: &str, value: &Value) -> bool {
    match expected {
        "object" => value.is_object(),
        "array" => value.is_array(),
        "string" => value.is_string(),
        "boolean" => value.is_boolean(),
        "number" => value.is_number(),
        "integer" => value.as_i64().is_some() || value.as_u64().is_some(),
        "null" => value.is_null(),
        _ => false,
    }
}

fn child(parent: &str, name: &str) -> String {
    if parent == "$" {
        name.to_owned()
    } else {
        format!("{parent}.{name}")
    }
}

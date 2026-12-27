use serde_json::{json, Value};

// Only export scalar settings. Preserve the native JSON types and field names.
pub fn fields(value: &Value) -> Vec<(Vec<String>, Value)> {
    fn walk(node: &Value, path: &mut Vec<String>, out: &mut Vec<(Vec<String>, Value)>) {
        if let Some(obj) = node.as_object() {
            for (name, child) in obj {
                path.push(name.clone());
                walk(child, path, out);
                path.pop();
            }
        } else if !path.is_empty() && (node.is_boolean() || node.is_number() || node.is_string()) {
            out.push((path.clone(), node.clone()));
        }
    }
    let mut result = vec![];
    walk(value, &mut vec![], &mut result);
    result
}

pub fn put(root: &mut Value, path: &[String], value: Value) {
    let mut dest = root;
    for key in path {
        dest = &mut dest[key.as_str()];
    }
    *dest = value;
}

pub fn snapshot(value: &Value) -> Value {
    let mut copy = json!({});
    for (path, v) in fields(value) {
        put(&mut copy, &path, v);
    }
    copy
}

pub(crate) fn lookup<'a>(mut root: &'a Value, path: &[String]) -> Option<(Vec<String>, &'a Value)> {
    let mut actual = vec![];
    for part in path {
        let obj = root.as_object()?;
        let key = if obj.contains_key(part) {
            part
        } else {
            obj.keys().find(|k| k.eq_ignore_ascii_case(part))?
        };
        actual.push(key.clone());
        root = obj.get(key)?;
    }
    if let Some(obj) = root.as_object() {
        let key = obj.keys().find(|k| k.eq_ignore_ascii_case("value"))?;
        actual.push(key.clone());
        root = obj.get(key)?;
    }
    Some((actual, root))
}

fn convert(src: &Value, current: &Value) -> Option<Value> {
    let text = src
        .as_str()
        .map(str::to_owned)
        .unwrap_or_else(|| src.to_string());
    match current {
        Value::Bool(_) => match text.to_ascii_lowercase().as_str() {
            "true" | "1" => Some(json!(true)),
            "false" | "0" => Some(json!(false)),
            _ => None,
        },
        Value::String(_) => Some(Value::String(text)),
        Value::Number(_) if src.is_number() => Some(src.clone()),
        Value::Number(_) => text.parse::<serde_json::Number>().ok().map(Value::Number),
        _ => None,
    }
}

fn same(a: &Value, b: &Value) -> bool {
    a == b || (a.is_number() && b.is_number() && a.as_f64() == b.as_f64())
}

pub struct Plan {
    pub patch: Value,
    pub matched: usize,
    pub changed: usize,
    pub skipped: Vec<String>,
}
pub fn plan(source: &Value, current: &Value) -> Plan {
    let mut plan = Plan {
        patch: json!({}),
        matched: 0,
        changed: 0,
        skipped: vec![],
    };
    for (path, desired) in fields(source) {
        let Some((target, old)) = lookup(current, &path) else {
            plan.skipped.push(path.join("."));
            continue;
        };
        let Some(new) = convert(&desired, old) else {
            plan.skipped.push(path.join("."));
            continue;
        };
        plan.matched += 1;
        if !same(old, &new) {
            put(&mut plan.patch, &target, new);
            plan.changed += 1;
        }
    }
    plan
}

#[test]
fn match_legacy_types_and_nested_settings() {
    let source =
        json!({"general":{"Width":"1920","VSync":"1","Unknown":1},"Volume":{"Music":"0.25"}});
    let current = json!({"General":{"Width":1280,"VSync":false},"Volume":{"Music":{"value":0.25}}});
    let p = plan(&source, &current);
    assert_eq!((p.matched, p.changed, p.skipped.len()), (3, 2, 1));
    assert_eq!(p.patch, json!({"General":{"Width":1920,"VSync":true}}));
}

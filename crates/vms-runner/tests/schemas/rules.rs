//! A check of a value against a JSON Schema.
use serde_json::Value;

/// The parts of JSON Schema that the files here use. Any other rule panics,
/// so that none is silently left out.
pub struct Schema(pub Value);

fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(a), Value::Number(b)) => a.as_f64() == b.as_f64(),
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same(a, b))
        }
        _ => a == b,
    }
}

impl Schema {
    pub fn accepts(&self, value: &Value) -> bool {
        self.check(&self.0, value)
    }

    fn check(&self, node: &Value, value: &Value) -> bool {
        let Value::Object(node) = node else {
            return node.as_bool().unwrap();
        };
        let list = |rule: &Value| rule.as_array().unwrap().clone();
        let number = |limit: fn(f64, f64) -> bool, rule: &Value| {
            let rule = rule.as_f64().unwrap();
            value.as_f64().is_none_or(|x| limit(x, rule))
        };
        let size = |rule: &Value| rule.as_u64().unwrap() as usize;
        node.iter().all(|(key, rule)| match key.as_str() {
            "$schema" | "$defs" | "title" | "description" | "default" => true,
            // Read with their partners below.
            "then" | "else" | "minContains" | "maxContains" => true,
            "$ref" => {
                let definition = rule.as_str().unwrap().strip_prefix('#').unwrap();
                self.check(self.0.pointer(definition).unwrap(), value)
            }
            "type" => match rule.as_str().unwrap() {
                "object" => value.is_object(),
                "array" => value.is_array(),
                "string" => value.is_string(),
                "number" => value.is_number(),
                "integer" => value.is_u64(),
                other => panic!("type {other}"),
            },
            "const" => same(rule, value),
            "enum" => list(rule).iter().any(|allowed| same(allowed, value)),
            "pattern" => {
                assert_eq!(rule, "^[a-z][a-z0-9-]{0,47}$");
                value.as_str().is_none_or(|name| {
                    let inner = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
                    name.starts_with(|c: char| c.is_ascii_lowercase())
                        && name.len() <= 48
                        && name.chars().all(inner)
                })
            }
            "required" => value.as_object().is_none_or(|fields| {
                let known = |name: &Value| fields.contains_key(name.as_str().unwrap());
                list(rule).iter().all(known)
            }),
            "properties" => value.as_object().is_none_or(|fields| {
                let fits = |(name, x)| rule.get(name).is_none_or(|rule| self.check(rule, x));
                fields.iter().all(fits)
            }),
            "additionalProperties" => {
                assert_eq!(rule, false);
                let known = |name| node["properties"].get(name).is_some();
                value.as_object().is_none_or(|x| x.keys().all(known))
            }
            "items" => value.as_array().is_none_or(|items| {
                let first = node.get("prefixItems").map_or(0, |x| list(x).len());
                items.iter().skip(first).all(|x| self.check(rule, x))
            }),
            "prefixItems" => value.as_array().is_none_or(|items| {
                let mut pairs = items.iter().zip(rule.as_array().unwrap());
                pairs.all(|(x, rule)| self.check(rule, x))
            }),
            "contains" => value.as_array().is_none_or(|items| {
                let found = items.iter().filter(|x| self.check(rule, x)).count();
                (size(&node["minContains"])..=size(&node["maxContains"])).contains(&found)
            }),
            "minItems" => value.as_array().is_none_or(|x| x.len() >= size(rule)),
            "maxItems" => value.as_array().is_none_or(|x| x.len() <= size(rule)),
            "minimum" => number(|x, limit| x >= limit, rule),
            "maximum" => number(|x, limit| x <= limit, rule),
            "exclusiveMinimum" => number(|x, limit| x > limit, rule),
            "multipleOf" => number(|x, unit| (x / unit).fract() == 0., rule),
            "oneOf" => list(rule).iter().filter(|x| self.check(x, value)).count() == 1,
            "anyOf" => list(rule).iter().any(|x| self.check(x, value)),
            "allOf" => list(rule).iter().all(|x| self.check(x, value)),
            "if" => {
                let branch = if self.check(rule, value) {
                    "then"
                } else {
                    "else"
                };
                node.get(branch).is_none_or(|rule| self.check(rule, value))
            }
            other => panic!("rule {other}"),
        })
    }
}

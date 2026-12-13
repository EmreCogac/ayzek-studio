// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
use serde_json::{Map, Value};

/// Anahtarları sıralı (kanonik) JSON metni — hash'ler için kararlı.
pub fn canonical_json(v: &Value) -> String {
    fn sort(v: &Value) -> Value {
        match v {
            Value::Object(m) => {
                let mut keys: Vec<&String> = m.keys().collect();
                keys.sort();
                let mut out = Map::new();
                for k in keys {
                    out.insert(k.clone(), sort(&m[k]));
                }
                Value::Object(out)
            }
            Value::Array(a) => Value::Array(a.iter().map(sort).collect()),
            o => o.clone(),
        }
    }
    // serde_json `preserve_order` açık olsa bile sıra korunur çünkü anahtarlar sıralı eklendi.
    sort(v).to_string()
}

pub fn hash_json(v: &Value) -> String {
    ayzek_core::sha256_hex(canonical_json(v).as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn hash_ignores_key_order() {
        assert_eq!(
            hash_json(&json!({"a":1,"b":{"x":1,"y":2}})),
            hash_json(&json!({"b":{"y":2,"x":1},"a":1}))
        );
        assert_ne!(hash_json(&json!({"a":1})), hash_json(&json!({"a":2})));
    }
}

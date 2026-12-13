// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
use serde_json::Value;

/// Normalize edilmiş form şemasına göre **lenient** doğrulama (ADR-0003 §3.1): bilinmeyen alanlar reddedilmez.
pub fn validate_input(form_schema: &Value, input: &Value) -> Result<(), Vec<String>> {
    let mut schema = form_schema.clone();
    if let Some(o) = schema.as_object_mut() {
        o.remove("additionalProperties");
    }
    let validator =
        jsonschema::validator_for(&schema).map_err(|e| vec![format!("şema geçersiz: {e}")])?;
    let errors: Vec<String> = validator
        .iter_errors(input)
        .map(|e| {
            let path = e.instance_path.to_string();
            if path.is_empty() {
                e.to_string()
            } else {
                format!("{path}: {e}")
            }
        })
        .collect();
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn schema() -> Value {
        json!({"type":"object","required":["image_url"],"properties":{
            "image_url":{"type":"string"},
            "duration":{"type":"integer","minimum":1,"maximum":15},
            "resolution":{"type":"string","enum":["480p","720p"]}}})
    }

    #[test]
    fn accepts_valid_and_unknown_fields() {
        assert!(validate_input(
            &schema(),
            &json!({"image_url":"u","duration":8,"yeni_alan":true})
        )
        .is_ok());
    }

    #[test]
    fn reports_missing_range_and_enum_errors() {
        let e = validate_input(&schema(), &json!({"duration":99,"resolution":"4k"})).unwrap_err();
        assert_eq!(e.len(), 3, "{e:?}");
        assert!(e.iter().any(|m| m.contains("image_url")));
    }

    #[test]
    fn broken_schema_reports_error_not_panic() {
        assert!(validate_input(&json!({"type":"int"}), &json!({})).is_err());
    }
}

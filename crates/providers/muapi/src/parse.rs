// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
//! muapi yanıtlarını çekirdek tiplere çeviren savunmacı ayrıştırıcılar.
//! Yanıt şemaları OpenAPI'de boş olduğundan alan adları esnek aranır; kesin biçimler canlı doğrulanacaktır.
use ayzek_core::provider::{JobSnapshot, ModelSummary, ProviderCost, ProviderPhase};
use ayzek_core::Usd;
use serde_json::{json, Value};

pub fn truthy(v: Option<&Value>) -> bool {
    match v {
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_i64().map(|i| i != 0).unwrap_or(false),
        Some(Value::String(s)) => matches!(s.as_str(), "1" | "true" | "True"),
        _ => false,
    }
}

fn str_list(v: Option<&Value>) -> Vec<String> {
    v.and_then(|a| a.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default()
}

pub fn summary_from_record(r: &Value) -> Option<ModelSummary> {
    let name = r.get("name")?.as_str()?.to_string();
    let s = |k: &str| r.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
    Some(ModelSummary {
        name,
        description: s("description"),
        category: s("category"),
        family: s("family"),
        group_of: s("group_of"),
        list_cost: r.get("cost").and_then(Usd::from_json),
        dynamic_pricing: truthy(r.get("dynamic_pricing")),
        estimate_supported: r
            .get("estimate_endpoint")
            .map(|e| e.as_str().map(|s| !s.is_empty()).unwrap_or(false))
            .unwrap_or(false),
        endpoint: s("endpoint"),
        input_fields: str_list(r.get("input_fields")),
        required_fields: str_list(r.get("required_fields")),
        enabled: r.get("is_enabled").map(|v| truthy(Some(v))).unwrap_or(true),
        coming_soon: truthy(r.get("is_coming_soon")),
        quality_hint: None,
        raw: r.clone(),
    })
}

pub fn phase_from_status(s: &str) -> ProviderPhase {
    match s.to_ascii_lowercase().as_str() {
        "queued" | "pending" | "starting" | "created" => ProviderPhase::Queued,
        "completed" | "succeeded" | "success" | "done" | "finished" => ProviderPhase::Completed,
        "failed" | "error" | "errored" => ProviderPhase::Failed,
        "cancelled" | "canceled" => ProviderPhase::Cancelled,
        // processing | running | bilinmeyen → running (ADR-0005)
        _ => ProviderPhase::Running,
    }
}

/// `cost` alanı sayı, metin ya da `{amount_usd, refunded, ...}` nesnesi olabilir; header'lar yedek kaynaktır.
pub fn parse_cost(
    body: &Value,
    usd_header: Option<&str>,
    refunded_header: Option<&str>,
) -> Option<ProviderCost> {
    let obj = body.get("cost");
    let amount = match obj {
        Some(Value::Object(o)) => o
            .get("amount_usd")
            .or_else(|| o.get("usd"))
            .and_then(Usd::from_json),
        Some(v) => Usd::from_json(v),
        None => None,
    }
    .or_else(|| usd_header.and_then(Usd::parse_decimal));
    let refunded = obj
        .and_then(|o| o.get("refunded"))
        .map(|v| truthy(Some(v)))
        .unwrap_or(false)
        || refunded_header
            .map(|h| matches!(h.trim().to_ascii_lowercase().as_str(), "true" | "1" | "yes"))
            .unwrap_or(false);
    if amount.is_none() && !refunded && obj.is_none() {
        return None;
    }
    Some(ProviderCost {
        amount_usd: amount,
        refunded,
        raw: obj.cloned().unwrap_or(json!(null)),
    })
}

pub fn parse_snapshot(
    body: &Value,
    usd_header: Option<&str>,
    refunded_header: Option<&str>,
) -> JobSnapshot {
    let status = body
        .get("status")
        .and_then(|s| s.as_str())
        .unwrap_or("processing");
    let mut phase = phase_from_status(status);
    let error = body.get("error").and_then(|e| match e {
        Value::String(s) if !s.trim().is_empty() => Some(s.clone()),
        Value::Object(_) => Some(e.to_string()),
        _ => None,
    });
    if error.is_some() && phase != ProviderPhase::Cancelled {
        phase = ProviderPhase::Failed;
    }
    let mut outputs: Vec<String> = Vec::new();
    let mut text: Option<String> = body.get("text").and_then(|t| t.as_str()).map(String::from);
    if let Some(arr) = body.get("outputs").and_then(|o| o.as_array()) {
        for o in arr {
            match o {
                Value::String(s) if s.starts_with("http://") || s.starts_with("https://") => {
                    outputs.push(s.clone())
                }
                Value::String(s) => text = text.or(Some(s.clone())),
                Value::Object(m) => {
                    if let Some(u) = m.get("url").and_then(|u| u.as_str()) {
                        outputs.push(u.to_string());
                    }
                }
                _ => {}
            }
        }
    }
    if outputs.is_empty() {
        if let Some(Value::String(u)) = body.get("output") {
            if u.starts_with("http") {
                outputs.push(u.clone());
            } else {
                text = text.or(Some(u.clone()));
            }
        }
    }
    if phase != ProviderPhase::Failed
        && phase != ProviderPhase::Cancelled
        && !outputs.is_empty()
        && phase != ProviderPhase::Completed
        && body.get("status").is_none()
    {
        phase = ProviderPhase::Completed;
    }
    JobSnapshot {
        phase,
        outputs,
        text,
        cost: parse_cost(body, usd_header, refunded_header),
        error,
        nsfw: body.get("has_nsfw_contents").map(|v| match v {
            Value::Array(a) => a.iter().any(|x| truthy(Some(x))),
            other => truthy(Some(other)),
        }),
        raw: body.clone(),
    }
}

/// `estimate-cost` yanıtından USD tutarı (alan adı esnek).
pub fn parse_estimate(body: &Value) -> Option<Usd> {
    if let Some(n) = Usd::from_json(body) {
        return Some(n);
    }
    for k in [
        "amount_usd",
        "cost_usd",
        "estimated_cost_usd",
        "estimated_cost",
        "usd",
        "price",
        "total",
        "cost",
    ] {
        if let Some(v) = body.get(k) {
            if let Some(o) = v.as_object() {
                if let Some(n) = o
                    .get("amount_usd")
                    .or_else(|| o.get("usd"))
                    .and_then(Usd::from_json)
                {
                    return Some(n);
                }
            } else if let Some(n) = Usd::from_json(v) {
                return Some(n);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_real_list_fixture_completely() {
        let v: Value =
            serde_json::from_str(include_str!("../tests/fixtures/models_list.json")).unwrap();
        let recs = v["models"].as_array().unwrap();
        let sums: Vec<ModelSummary> = recs.iter().filter_map(summary_from_record).collect();
        assert_eq!(sums.len(), 878, "tüm katalog kayıtları ayrıştırılmalı");
        assert_eq!(sums.iter().filter(|s| s.coming_soon).count(), 8);
        assert_eq!(sums.iter().filter(|s| s.estimate_supported).count(), 863);
        assert!(sums.iter().all(|s| s.enabled && s.list_cost.is_some()));
        let g = sums
            .iter()
            .find(|s| s.name == "grok-imagine-video-1-5-image-to-video")
            .unwrap();
        assert_eq!(g.endpoint, "/api/v1/grok-imagine-video-1-5-image-to-video");
        assert!(g.input_fields.contains(&"last_image".to_string()));
    }

    #[test]
    fn status_mapping_follows_spec() {
        assert_eq!(phase_from_status("queued"), ProviderPhase::Queued);
        assert_eq!(phase_from_status("pending"), ProviderPhase::Queued);
        assert_eq!(phase_from_status("processing"), ProviderPhase::Running);
        assert_eq!(phase_from_status("completed"), ProviderPhase::Completed);
        assert_eq!(phase_from_status("failed"), ProviderPhase::Failed);
        assert_eq!(phase_from_status("cancelled"), ProviderPhase::Cancelled);
        assert_eq!(phase_from_status("tuhaf"), ProviderPhase::Running);
    }

    #[test]
    fn snapshot_completed_with_cost_object() {
        let b = json!({"id":"r1","status":"completed","outputs":["https://cdn/x.mp4"],"cost":{"amount_usd":0.4,"amount_credits":40,"bonus_credits_used":0,"refunded":false},"has_nsfw_contents":[false]});
        let s = parse_snapshot(&b, None, None);
        assert_eq!(s.phase, ProviderPhase::Completed);
        assert_eq!(s.outputs, vec!["https://cdn/x.mp4"]);
        assert_eq!(s.cost.unwrap().amount_usd, Some(Usd(400_000)));
        assert_eq!(s.nsfw, Some(false));
    }

    #[test]
    fn snapshot_error_forces_failed_and_header_cost_fallback() {
        let s = parse_snapshot(
            &json!({"status":"completed","error":"NSFW içerik","outputs":[]}),
            Some("0.25"),
            Some("true"),
        );
        assert_eq!(s.phase, ProviderPhase::Failed);
        assert_eq!(s.error.as_deref(), Some("NSFW içerik"));
        let c = s.cost.unwrap();
        assert_eq!(c.amount_usd, Some(Usd(250_000)));
        assert!(c.refunded);
        let s = parse_snapshot(&json!({"status":"processing","error":""}), None, None);
        assert_eq!(s.phase, ProviderPhase::Running, "boş error hata sayılmaz");
        assert!(s.cost.is_none());
    }

    #[test]
    fn text_outputs_for_llm_and_stt() {
        let s = parse_snapshot(
            &json!({"status":"completed","outputs":["merhaba dünya"]}),
            None,
            None,
        );
        assert!(s.outputs.is_empty());
        assert_eq!(s.text.as_deref(), Some("merhaba dünya"));
    }

    #[test]
    fn estimate_shapes() {
        assert_eq!(parse_estimate(&json!({"cost": 0.06})), Some(Usd(60_000)));
        assert_eq!(
            parse_estimate(&json!({"estimated_cost_usd": "1.2"})),
            Some(Usd(1_200_000))
        );
        assert_eq!(
            parse_estimate(&json!({"cost": {"amount_usd": 0.5}})),
            Some(Usd(500_000))
        );
        assert_eq!(parse_estimate(&json!(0.07)), Some(Usd(70_000)));
        assert_eq!(parse_estimate(&json!({"hello":"world"})), None);
    }
}

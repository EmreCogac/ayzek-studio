// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
use serde::{Deserialize, Serialize};
use std::fmt;
use std::ops::{Add, AddAssign, Sub};

/// USD tutarı, mikro-dolar (1e-6 USD) olarak. Hiçbir yerde `f64` para saklanmaz.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
)]
#[serde(transparent)]
pub struct Usd(pub i64);

impl Usd {
    pub const ZERO: Usd = Usd(0);
    pub fn micro(self) -> i64 {
        self.0
    }
    /// Ondalık USD'den en yakın mikro-dolara.
    pub fn from_f64(v: f64) -> Usd {
        Usd((v * 1_000_000.0).round() as i64)
    }
    /// "0.0123" gibi ondalık metinden (tam kesinlik, yuvarlamadan) çevirir.
    pub fn parse_decimal(s: &str) -> Option<Usd> {
        let s = s.trim();
        let (neg, s) = match s.strip_prefix('-') {
            Some(r) => (true, r),
            None => (false, s),
        };
        let (int, frac) = s.split_once('.').unwrap_or((s, ""));
        if int.is_empty() && frac.is_empty() {
            return None;
        }
        if !int.chars().all(|c| c.is_ascii_digit()) || !frac.chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
        let mut frac6: String = frac.chars().take(6).collect();
        while frac6.len() < 6 {
            frac6.push('0');
        }
        let i: i64 = if int.is_empty() { 0 } else { int.parse().ok()? };
        let f: i64 = frac6.parse().ok()?;
        // 7. hane >= 5 ise yukarı yuvarla
        let round_up = frac.chars().nth(6).map(|c| c >= '5').unwrap_or(false) as i64;
        let v = i
            .checked_mul(1_000_000)?
            .checked_add(f)?
            .checked_add(round_up)?;
        Some(Usd(if neg { -v } else { v }))
    }
    /// JSON sayı/metin değerinden.
    pub fn from_json(v: &serde_json::Value) -> Option<Usd> {
        match v {
            serde_json::Value::Number(n) => {
                Usd::parse_decimal(&n.to_string()).or_else(|| n.as_f64().map(Usd::from_f64))
            }
            serde_json::Value::String(s) => Usd::parse_decimal(s),
            _ => None,
        }
    }
    pub fn as_f64(self) -> f64 {
        self.0 as f64 / 1_000_000.0
    }
}

impl fmt::Display for Usd {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "${:.4}", self.as_f64())
    }
}
impl Add for Usd {
    type Output = Usd;
    fn add(self, o: Usd) -> Usd {
        Usd(self.0 + o.0)
    }
}
impl Sub for Usd {
    type Output = Usd;
    fn sub(self, o: Usd) -> Usd {
        Usd(self.0 - o.0)
    }
}
impl AddAssign for Usd {
    fn add_assign(&mut self, o: Usd) {
        self.0 += o.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_decimals_exactly() {
        assert_eq!(Usd::parse_decimal("0.06"), Some(Usd(60_000)));
        assert_eq!(Usd::parse_decimal("1"), Some(Usd(1_000_000)));
        assert_eq!(Usd::parse_decimal("0.1234567"), Some(Usd(123_457)));
        assert_eq!(Usd::parse_decimal("-0.5"), Some(Usd(-500_000)));
        assert_eq!(Usd::parse_decimal("abc"), None);
        assert_eq!(Usd::parse_decimal(""), None);
    }

    #[test]
    fn from_json_handles_numbers_and_strings() {
        assert_eq!(Usd::from_json(&serde_json::json!(0.06)), Some(Usd(60_000)));
        assert_eq!(
            Usd::from_json(&serde_json::json!("2.5")),
            Some(Usd(2_500_000))
        );
        assert_eq!(Usd::from_json(&serde_json::json!(null)), None);
    }
}

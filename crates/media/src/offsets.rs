// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
//! `xfade`/`acrossfade` zaman planı — **saf** fonksiyonlar (SPEC 7). Tüm süreler milisaniye (tamsayı; kayan nokta hatası yok).

/// Bir sahnenin kırpma + hız sonrası süresi. `out_ms = None` → kaynağın sonuna kadar.
pub fn scene_duration_ms(
    src_ms: i64,
    trim_in_ms: i64,
    trim_out_ms: Option<i64>,
    speed: f64,
) -> i64 {
    let end = trim_out_ms.unwrap_or(src_ms).min(src_ms);
    let len = (end - trim_in_ms.max(0)).max(0);
    (len as f64 / speed).round() as i64
}

/// Geçiş süresi, komşu sahnelerin yarısından uzun olamaz (zincirde ardışık iki geçiş çakışmasın).
pub fn effective_transition_ms(requested_ms: i64, left_ms: i64, right_ms: i64) -> i64 {
    requested_ms.max(0).min(left_ms / 2).min(right_ms / 2)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Timeline {
    /// i. geçişin `xfade offset` değeri (i = 0..n-2).
    pub offsets_ms: Vec<i64>,
    /// Kırpılmış (etkin) geçiş süreleri.
    pub transitions_ms: Vec<i64>,
    /// Toplam çıktı süresi = Σ sahne − Σ geçiş.
    pub total_ms: i64,
}

/// `durations_ms`: n sahne; `requested_transitions_ms`: n-1 geçiş (0 = kesme).
pub fn plan(durations_ms: &[i64], requested_transitions_ms: &[i64]) -> Timeline {
    let n = durations_ms.len();
    if n == 0 {
        return Timeline {
            offsets_ms: vec![],
            transitions_ms: vec![],
            total_ms: 0,
        };
    }
    let mut offsets = Vec::with_capacity(n.saturating_sub(1));
    let mut trans = Vec::with_capacity(n.saturating_sub(1));
    let mut running = durations_ms[0]; // şimdiye dek birleşmiş uzunluk
    for i in 1..n {
        let req = requested_transitions_ms.get(i - 1).copied().unwrap_or(0);
        let t = effective_transition_ms(req, durations_ms[i - 1], durations_ms[i]);
        offsets.push(running - t);
        trans.push(t);
        running = running + durations_ms[i] - t;
    }
    Timeline {
        offsets_ms: offsets,
        transitions_ms: trans,
        total_ms: running,
    }
}

pub fn secs(ms: i64) -> String {
    format!("{:.3}", ms as f64 / 1000.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn three_clips_with_two_transitions() {
        // 4s + 3s + 5s, geçişler 0.5s ve 1.0s → toplam 12 − 1.5 = 10.5s
        let t = plan(&[4000, 3000, 5000], &[500, 1000]);
        assert_eq!(t.offsets_ms, vec![3500, 5500]);
        assert_eq!(t.total_ms, 10_500);
    }

    #[test]
    fn hard_cuts_have_zero_transition() {
        let t = plan(&[2000, 2000, 2000], &[0, 0]);
        assert_eq!((t.offsets_ms.clone(), t.total_ms), (vec![2000, 4000], 6000));
    }

    #[test]
    fn long_transition_is_clamped_to_half_of_neighbours() {
        let t = plan(&[1000, 4000], &[1500]);
        assert_eq!(t.transitions_ms, vec![500]);
        assert_eq!(t.total_ms, 4500);
    }

    #[test]
    fn single_and_empty() {
        assert_eq!(plan(&[3000], &[]).total_ms, 3000);
        assert_eq!(plan(&[], &[]).total_ms, 0);
    }

    #[test]
    fn scene_duration_applies_trim_and_speed() {
        assert_eq!(scene_duration_ms(10_000, 0, None, 1.0), 10_000);
        assert_eq!(scene_duration_ms(10_000, 2_000, Some(6_000), 1.0), 4_000);
        assert_eq!(scene_duration_ms(10_000, 0, Some(8_000), 2.0), 4_000);
        assert_eq!(scene_duration_ms(10_000, 0, Some(4_000), 0.5), 8_000);
        assert_eq!(
            scene_duration_ms(5_000, 6_000, None, 1.0),
            0,
            "kırpma başı kaynağın ötesinde"
        );
        assert_eq!(
            scene_duration_ms(5_000, 0, Some(99_000), 1.0),
            5_000,
            "kırpma sonu kaynağı aşamaz"
        );
    }

    proptest! {
        // SPEC kabulü: süre = toplam − geçişler; ofsetler monoton, geçişler sınırlar içinde.
        #[test]
        fn total_equals_sum_minus_transitions(ds in prop::collection::vec(200i64..20_000, 1..8), ts in prop::collection::vec(0i64..3_000, 0..8)) {
            let tl = plan(&ds, &ts);
            let sum: i64 = ds.iter().sum();
            let tsum: i64 = tl.transitions_ms.iter().sum();
            prop_assert_eq!(tl.total_ms, sum - tsum);
            prop_assert!(tl.offsets_ms.windows(2).all(|w| w[0] <= w[1]));
            prop_assert!(tl.offsets_ms.iter().all(|o| *o >= 0));
            for (i, t) in tl.transitions_ms.iter().enumerate() {
                prop_assert!(*t <= ds[i] / 2 && *t <= ds[i + 1] / 2);
            }
        }
    }
}

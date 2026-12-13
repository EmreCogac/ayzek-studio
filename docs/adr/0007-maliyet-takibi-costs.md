# ADR-0007: Maliyet takibi (`costs` crate'i) — kredi/cüzdan yok

- Durum: Kabul edildi · Tarih: 2026-12-02 · Önceki ADR-0007 (kredi/ledger) **geçersiz**.

## Bağlam
Kredi, cüzdan, ödeme ve fiyat çarpanı kalktı. Gereken: sağlayıcıya ne harcandığını **USD** olarak kaydetmek, raporlamak, bütçe aşımını önlemek, belirli eşiğin üstündeki işlerde onay almak.

## Karar
- **Para tipi:** `Usd(i64)` mikro-dolar (`f64` yok). Sağlayıcı ondalık değerleri string/`f64`'ten **yuvarlanarak** (en yakın µ$) çevrilir.
- **`cost_records`** (yalnızca ekleme): `kind ∈ {estimate, actual, adjustment}`, `amount_usd_micro`, `job_id`, `user_id`, `provider_id`, `model_name`, `capability`, `source (estimate_endpoint|submit_ack|result_cost|header|static_list)`, `at`. Job satırında `cost_estimate_usd_micro` / `cost_actual_usd_micro` özet olarak tutulur.
- **Tahmin:** önce `estimate_cost` (sağlayıcı); yoksa/hata ise katalogdaki statik `cost` (kaynak `static_list`); ikisi de yoksa job **onaya düşer** (kör harcama yok).
- **Gerçek maliyet:** sağlayıcının sonuçtaki `cost.amount_usd` (veya `X-MuAPI-Cost-USD`); `refunded` ise `actual = 0` + `adjustment` kaydı. Yoksa `actual = estimate` (kaynak işaretlenir).
- **Bütçeler (`budgets`):** kapsam `global | user | provider | model`, dönem `daily | weekly | monthly` (UTC), `limit_usd_micro`, `mode ∈ {warn, block, approve}`, `active`. Job oluşturulurken `harcanan(dönem) + bekleyen_tahminler + bu_tahmin > limit` ise: `block` → `402`-benzeri `budget_exceeded` (409); `approve` → job `awaiting_approval`; `warn` → job devam, yanıtta uyarı ve olay.
- **Onay eşiği:** `organization.settings.approval_threshold_usd_micro` (NULL = kapalı). Tahmin ≥ eşik ise job `awaiting_approval`; **owner/admin** onaylar (`POST /api/jobs/{id}/approve|reject`). Onay bekleyen tahminler "bekleyen" toplamına dahildir. `member` kendi işini onaylayamaz.
- **Flow'lar:** ebeveyn job toplam tahmini üzerinden tek onay/bütçe kontrolü yapar; çocuk job'lar onaydan muaftır (`billing_job_id`→ ebeveyn). Gerçek maliyetler çocuklarda kaydedilir, ebeveyn toplamı raporlar.
- **Raporlar:** `GET /api/costs/summary?from&to&group_by=day|provider|model|user|capability` (gerçek maliyet; tahminler ayrı alan). CSV dışa aktarma. Sağlayıcı bakiye anlık görüntüsü (`provider_balance_snapshots`) ve eşik uyarısı (event + metrik).
- **Sağlayıcı key'i yok/geçersiz** → job oluşturulmaz.

## Sonuçlar
+ Kredi kavramı kalktığı için ledger invariant'ları yok; yerine "özet = kayıtların toplamı" invariant'ı (test edilir).
− Bütçe kontrolü ile job yazımı arasında yarış: kontrol, org için `pg_advisory_xact_lock` altında yapılır.

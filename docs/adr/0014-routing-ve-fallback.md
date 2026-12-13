# ADR-0014: Routing politikası ve fallback

- Durum: Önerildi · Tarih: 2026-12-02
- **Revize (ADR-0000):** `tenant_id`, kredi/cüzdan/ledger ve BYOK kavramları kaldırıldı (tek organizasyon, USD maliyet kaydı — ADR-0007). Metindeki ilgili ifadeleri bu notla okuyun.

## Bağlam
SPEC 2.3: aynı capability için birden çok sağlayıcı/model olduğunda varsayılan model, kalite katmanı, fiyat tavanı, **fallback sırası**. Faz 4 kabulü: fallback test edildi.
Riskler: fallback modelin fiyatı/çıktısı/şeması farklıdır; **LoRA** ve **avatar tutarlılığı** sağlayıcıya/modele bağlıdır; kullanıcı seçtiği modeli açıkça istemiş olabilir.

## Karar
- **İki istek tipi:** (a) **Açık model** (kullanıcı formdan model seçti): fallback **yok** (kullanıcı kararı). (b) **Capability isteği** (flow/avatar/editör/API `capability=…`): `RoutingPolicy` çözümler.
- `routing_policies(tenant_id NULL=platform, capability, quality_tier?, max_price_usd_micro?, default_model_id)` + `routing_policy_steps(policy_id, position, provider_model_id)` sıralı fallback listesi. Çözümleme: tenant politikası > platform politikası > registry'deki `is_default_for_capability`.
- **Yürütme (`jobs::router`):** ilk uygun adayı seç (enabled, coming_soon değil, tavan fiyat altında, `capability_traits` isteği karşılıyor: ör. `last_frame`, `audio_seconds`). Submit **tanımlı hatalarda** sonrakine geçer:
  `provider_unavailable (5xx/timeout)`, `rate_limited`, `model_disabled`, `moderation_not_available`; **geçmez**: kullanıcı girdi hatası (4xx şema), içerik reddi (moderasyon), bakiye yetersiz.
- **Her deneme ayrı `jobs` satırı değil, aynı job üzerinde `attempts`** (+ `job_attempts` kaydı: aday, sonuç, süre) — çıktı tek job; ledger tek rezervasyon, **aday değişince yeniden `estimate`** ve rezervasyon farkı ayarlanır (yetmiyorsa fallback atlanır/uyarı).
- **Sağlayıcıda ücretlenen ama başarısız** denemeler `job_attempts.cost` ile kaydedilir ve iade politikasına bağlanır.
- **Kısıtlar:** `avatar.lora` taşıyan istek yalnızca LoRA'nın eğitildiği sağlayıcı+taban modele yönlenir (**fallback sınırlı**); `ImageReference` ile üretilmiş karakter sayfası hangi modelle üretildiyse onunla tutarlılık uyarısı UI'da gösterilir.
- Politika yönetimi admin panelde (Faz 4); Faz 1'de tablolar + "varsayılan model" çözümleyicisi vardır.

## Alternatifler
- Her denemede yeni job: kredi/flow izleme karmaşık. Reddedildi.
- Sessiz fallback (kullanıcıya göstermeden): fiyat/kalite sürprizi. Reddedildi — sonuç kartında "Şu modelle üretildi (fallback)" rozeti.

## Sonuçlar
+ Faz 4 kabul testi: mock-A hata verir → mock-B ile aynı kanonik girdi tamamlanır, ledger doğru.
− Kanonik eşleme kalitesi fallback başarısını belirler (ADR-0002 sözleşme testleri).

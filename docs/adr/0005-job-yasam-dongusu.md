# ADR-0005: Job durum makinesi, webhook, poller ve idempotency

- Durum: Önerildi · Tarih: 2026-12-02
- **Revize (ADR-0000):** `tenant_id`, kredi/cüzdan/ledger ve BYOK kavramları kaldırıldı (tek organizasyon, USD maliyet kaydı — ADR-0007). Metindeki ilgili ifadeleri bu notla okuyun.

## Bağlam
SPEC 3 "bizim enum'umuz" diyor ama tanımlamıyor; webhook imzasız; muapi submit için idempotency anahtarı sunmuyor; iptal uç noktası kararlı API'de değil
(`/app/cancel_prediction/{request_id}`, canlı OpenAPI). Submit ile DB yazımı arasında çökme penceresi ("hayalet job") var.

## Karar

### 5.1 Durum makinesi (`jobs.status`)
```
queued ─▶ preparing ─▶ submitting ─▶ submitted ─▶ running ─▶ mirroring ─▶ completed
   │         │            │             │           │           │
   └─────────┴────────────┴─────────────┴───────────┴───────────┴──▶ failed
   (kullanıcı) ─────────────────────────────────────────────────────▶ cancelled
```
- `queued`: kredi rezerve edildi, görev kuyrukta. `preparing`: girdi asset'leri sağlayıcıya yükleniyor (cache: `asset_provider_urls`).
- `submitting`: **submit çağrısından ÖNCE** yazılır (write-ahead). `submitted`: `external_id` alındı. `running`: sağlayıcı `processing` dedi.
- `mirroring`: sağlayıcı `completed`, çıktılar kendi storage'ımıza indiriliyor. `completed` yalnızca aynalama + ffprobe + thumbnail bitince.
- Terminal: `completed | failed | cancelled`. Zaman aşımı `failed` + `error_code=timeout`; sağlayıcı iadesi `error_code=provider_refunded` bilgisiyle işlenir.
- Geçişler tek fonksiyondan (`jobs::state::transition`) yapılır; geçersiz geçiş derleme/test zamanında yakalanır; her geçiş `job_events`'e yazılır (SSE kaynağı + denetim).
- Sağlayıcı durumları (`queued|pending|processing|completed|failed|cancelled`) → `JobSnapshot.phase` ile eşlenir; bilinmeyen durum `running` sayılıp uyarı loglanır.

### 5.2 Hayalet job (çökme penceresi)
Submit gönderildi ama `external_id` yazılmadan süreç öldü → job `submitting`'de kalır. `reconcile` görevi: `submitting` ve `updated_at < now()-N dk` olanlar için
`GET /history` (cursor) üzerinde istek zamanı + girdi hash'iyle eşleşen kayıt arar; bulursa `submitted`'a alır, **bulamazsa güvenli yol**: job `failed(error_code=submit_unknown)` + rezervasyon iadesi
(çift ücret riskini kullanıcıya "yeniden dene" olarak bırakır). Bu davranış `reconcile.rs` testleriyle (mock'ta çökme enjeksiyonu) doğrulanır.

### 5.3 Webhook
- URL: `POST {PUBLIC_BASE_URL}/hooks/{provider}/{job_id}/{token}`, `token = base64url(HMAC-SHA256(HOOK_SECRET, job_id))` (durumsuz, job'a özel, tahmin edilemez).
  Sağlayıcıya `?webhook=<bu url>` olarak verilir (**`webhook_url` gövde alanı canlı OpenAPI'de hiçbir path'te yok; legacy bunu body'ye yazıyordu → kullanılmaz**).
- Handler: token'ı sabit zamanlı doğrula → `webhook_receipts`'e yaz (dedupe) → `poll:{job_id}` görevini `run_at=now()` ile **kuyruğa al** → `200`. Gövdedeki içeriğe **güvenilmez**; sonuç her zaman `GET /predictions/{id}/result` ile alınır.
- Token URL'de olduğu için sağlayıcı/ters-proxy log'larında görünür; ödünleşim kabul: token yalnızca o job için yetkili ve job terminal olunca geçersiz sayılır.
- `PUBLIC_BASE_URL` yoksa/erişilemezse webhook hiç eklenmez; yalnızca poller çalışır (sistem webhook'suz da doğru çalışmalı).

### 5.4 Poller
Üstel backoff 2 sn → 30 sn (jitter), model/capability başına `max_duration` (video 20 dk, avatar 30 dk; config). Süre aşımı → `failed(timeout)` + iade.
Webhook gelmişse poll öne alınır; poller yine de çalışır (webhook kaybolursa kurtarır).

### 5.5 Idempotency
- İstemci tarafı: `Idempotency-Key` header'ı → `jobs(tenant_id, idempotency_key)` UNIQUE; aynı anahtar+aynı girdi hash'i ⇒ mevcut job döner, farklı girdi ⇒ `409`.
- Sağlayıcı tarafı: submit yalnızca `submitting→submitted` geçişi bir kez yapıldığı için tekrar edilmez; poll/mirror idempotent.
- Aynalama: `assets` UNIQUE `(tenant_id, sha256)` + `job_assets` UNIQUE; aynı çıktı iki kez indirilirse mevcut asset yeniden kullanılır.

### 5.6 İptal
`provider.capabilities().cancel`: `None` (varsayılan muapi — endpoint kararlı API'de değil) ⇒ job bizde `cancelled`, rezervasyon **config'e göre** iade (varsayılan: iade etme, çünkü sağlayıcı yine de ücretlendirebilir);
sonuç gelirse mirror edilmez, sağlayıcı medyası `delete_media` ile silinir. `Experimental` ⇒ iptal denenir, başarısızlık normal akışa düşer.

### 5.7 Kredi etkileşimi
Rezervasyon `queued`'a girerken (aynı transaction), yakalama `completed`'a geçerken, iade `failed/cancelled`'a geçerken yapılır — **hepsi durum geçişiyle aynı transaction'da** (ADR-0007).

## Alternatifler
- Webhook gövdesine güvenmek (legacy yaptı): imza yok ⇒ sahte `completed` ile çıktı URL'si enjekte edilebilir. Reddedildi.
- Event sourcing: `job_events` zaten denetim izi sağlıyor; tam ES gereksiz karmaşa. Reddedildi.

## Sonuçlar
+ Çökme, çift webhook, kayıp webhook, çift submit senaryoları testlenebilir (mock provider hata enjeksiyonu).
− `reconcile` `GET /history` yapısına bağımlı; biçim doğrulanmadı (Faz 1'de sandbox ile).

## Doğrulanacaklar
- `/api/v1/history` yanıt alanları ve `request_id` ile eşleştirilebilirliği.
- Sandbox key ile `X-MuAPI-Cost-*` header'larının ve `cost.refunded` alanının gerçek biçimi.

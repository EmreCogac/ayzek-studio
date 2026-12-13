# Canlıda doğrulanacaklar

Geliştirme boyunca **hiçbir gerçek sağlayıcıya istek atılmadı** (sandbox dahil; ADR-0000). Aşağıdakiler spec, legacy kod ve daha önce okunan **herkese açık** muapi OpenAPI/katalog anlık görüntüsünden (2026-12-02) türetilen varsayımlardır. İlk canlı denemede **sandbox key** (`is_test: true`) ile, tahmin gösterildikten sonra doğrulayın. Her madde: *varsayım → nasıl doğrulanır → yanlışsa nerede düzeltilir*.

## A. muapi (Faz 1)
| # | Varsayım | Doğrulama | Düzeltme yeri |
|---|---|---|---|
| A1 | `GET /api/v1/models` ve `/models/{name}` **anahtarsız** çalışır (anlık görüntüde öyleydi); 878 model, 8 `is_coming_soon`, 863'ünde `estimate_endpoint` | Katalog senkronu (Yönetim → "Şimdi senkronize et"); log'da `listed=878` | `providers/muapi/src/parse.rs` |
| A2 | `/models/{name}` yanıtı `input_schema.schemas.input_data` altında; tipler `"int"`, `minValue/maxValue/step`, `field` ipucu | **Tüm 878 şemanın normalizasyonu**: sync raporunda `errors` boş mu; `type` değer envanteri (bilinmeyen tip → `string`'e düşer, sessizce) | `providers/muapi/src/schema.rs` |
| A3 | Webhook yalnızca `?webhook=<url>` query ile verilir; gövdede `webhook_url` yok | `PUBLIC_BASE_URL` set + sandbox job; hook'un çağrıldığını `webhook_receipts` tablosunda görün | `providers/muapi/src/lib.rs` (`submit`) |
| A4 | Webhook'ta imza yok → token URL'de; sağlayıcı `?`li URL'ye ek parametre eklemeden çağırır | Aynı test; 403 alınıyorsa token yolunu kontrol | `jobs/src/webhook.rs` |
| A5 | `POST /models/{name}/estimate-cost` yanıtı USD tutarı içerir (alan adı **bilinmiyor**: `amount_usd`/`cost_usd`/`estimated_cost`/`usd`/`price`/`total`/`cost` denenir) | Bir modelde fiyat önizlemesi; "estimate-cost yanıtında USD tutarı bulunamadı" hatası alınırsa yanıt gövdesini bana iletin | `parse.rs::parse_estimate` |
| A6 | Submit yanıtı `{request_id, status, cost}`; `cost` sayı **veya** `{amount_usd, refunded...}` nesnesi; header'lar `X-MuAPI-Cost-USD/-Refunded` | Sandbox job; `cost_records` tablosundaki `source`/`amount` | `parse.rs::parse_cost` |
| A7 | `GET /predictions/{id}/result`: `{status, outputs:[url…], error, has_nsfw_contents}`; durumlar `queued|pending|processing|completed|failed|cancelled` | Sandbox job tamamlanması | `parse.rs::parse_snapshot` |
| A8 | **Sandbox key** gerçek maliyet döndürmez (0) — o durumda `actual=0` kaydedilir | Sandbox sonrası `cost_actual_usd_micro` | — |
| A9 | `POST /upload_file` (multipart `file`) → `{url}`; URL ≈1 saatte ölür (50 dk varsayıldı) | Yükleme + submit; süresi geçen URL'de yeniden yükleme | `muapi/lib.rs::upload`, `jobs/handlers/prepare.rs` |
| A10 | `DELETE /predictions/{id}/media` | "Sağlayıcı medyasını sil" ayarı açıkken tamamlanan job; log'da hata yok | `muapi/lib.rs::delete_media` |
| A11 | İptal: kararlı API'de yok → `cancel` desteklenmiyor (`/app/cancel_prediction/{id}` iç uç) | İptalin yalnız bizde olduğunu doğrulayın; sağlayıcı yine ücretlendirebilir | `ProviderCapabilities.cancel` |
| A12 | `GET /account/balance` yanıtında `balance_usd` (yoksa `usd`/`balance`) | Yönetim → "Bağlantıyı test et" | `muapi/lib.rs::account_balance` |
| A13 | Katalogdaki `cost` USD ve anlamlı (`cost_currency: USD`) | Liste maliyeti ↔ estimate karşılaştırması | — |
| A14 | HTTP 402 = sağlayıcı bakiyesi yetersiz; 422 gövdesi `detail[].msg` | Bakiyesi 0 bir hesapla submit | `muapi/lib.rs::map_status` |
| A15 | Kalite katmanı yalnızca bazı OpenAPI özetlerinde ("ad (balanced)", ≈536/1093 `/api/v1/*` op) | Katalog filtresinde "Belirsiz" oranı | `muapi::quality_hints`, `config/model-overrides` |
| A16 | `submitting`'de çökme sonrası `/history` ile eşleştirme **uygulanmadı**: belirsiz job `submit_unknown` ile kapatılır | Gerçek `/history` yanıt biçimine göre otomatik eşleştirme eklenebilir | `jobs/handlers/periodic.rs::reconcile` |
| A17 | `team_id`, `x-embed-code`, `x-whitelabel-studio` parametreleri kullanılmıyor | Ekip hesabı kullanılacaksa gerekir | — |

## B. LLM / ses (Faz 3–4'te eklendi — ilgili fazın dosyasına bakın)
| # | Varsayım | Doğrulama |
|---|---|---|
| B1 | OpenAI uyumlu `POST {origin}/v1/chat/completions` (`x-api-key` **ve** Bearer gönderilir), SSE `data: {...choices[0].delta.content}` + `[DONE]` | LLM çağrısı (prompt iyileştirici) + akış |
| B2 | `GET /api/v1/suno-voices` yanıtı dizi ya da `{voices|items:[…]}`; id alanı `id|voice_id|voice_db_id` | Ses klonlama sihirbazı |
| B3 | `POST /api/v1/suno-voice-clone/{request_id}/confirm` onay adımı | Ses klonlama |
| B4 | TTS ses listesi şemadaki `voice` `enum`'undan okunur (ayrı uç yok) | Ses seçimi ekranı |

## C. Altyapı
| # | Konu | Doğrulama |
|---|---|---|
| C1 | **MinIO/S3 yolu hiç doğrulanmadı** (bu ortamda MinIO imajları çekilemedi: Docker Hub'dan kaldırılmış, quay.io 401). Varsayılan yerel volume yolu compose ile doğrulandı | `docker compose --profile s3 up -d` + `STORAGE_BACKEND=s3`; yükleme + oynatma + silme |
| C2 | ffmpeg sürüm farkları | Golden render testleri Windows ffmpeg 9.0.1 ile geçti. İmajdaki **Debian ffmpeg 5.1.9** ile aynı filtre grafikleri (xfade+acrossfade, sıfır-süreli xfade kesmesi, sidechaincompress ducking + amix) container içinde elle çalıştırıldı ve geçti; `cargo test -p ayzek-media` imajda koşturulmadı |
| C3 | Public webhook erişimi + ters proxy/TLS | `PUBLIC_BASE_URL` ile sandbox job |

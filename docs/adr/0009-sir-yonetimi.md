# ADR-0009: Sağlayıcı key'leri ve sır yönetimi

- Durum: Kabul edildi (ADR-0000 ile revize) · Tarih: 2026-12-02

## Karar
- **Sağlayıcı anahtarları kurulumundur** (BYOK/tenant yok). Çözümleme: DB'deki şifreli `provider_credentials` (admin panelden girilir) → yoksa env (`MUAPI_API_KEY`, `FAL_API_KEY`). Anahtar API'den **asla geri dönmez** (`last4`, durum).
- **Zarf şifreleme:** `APP_MASTER_KEY` (32 bayt, base64, env) ile AES-256-GCM, rastgele 96-bit nonce, `AAD = provider_id || key_version`; `key_version` ile `rotate-keys` komutu.
- Bellekte `secrecy`; `Debug` maskeli; loglarda `webhook`, `token`, `ticket`, `x-api-key` maskelenir (test ile doğrulanır).
- `HOOK_SECRET` (HMAC) ayrı env. `PUBLIC_BASE_URL` boşsa webhook üretilmez.
- Mod: `providers.mode = sandbox|live` yalnızca etikettir; **otomatik testler hiçbir gerçek sağlayıcıya çıkmaz** (wiremock + mock). Canlı doğrulama listesi `docs/progress/canli-dogrulanacaklar.md`.

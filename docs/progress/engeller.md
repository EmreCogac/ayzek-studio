# Engeller ve açık sorunlar

Format: **ID — sorun — durum/geçici çözüm**. "3 denemede çözülemeyen" ve bilerek ertelenen maddeler.

- **E-1 — (ÇÖZÜLDÜ) S3 imzalı URL'lerin tarayıcıdan erişilebilirliği.** İç ağ adresiyle (`minio:9000`) üretilen imzalı URL tarayıcıda çözülmez. Varsayılan artık uygulamanın kendi imzalı `/api/assets/{id}/content` uç noktasıdır (S3 backend'den okur, Range destekli). Doğrudan S3 URL'si için `S3_PRESIGN=true` (uç nokta tarayıcıdan erişilebilir olmalı).
- **E-2 — `cargo deny` yerel makinede kurulu değil** (derleme süresi nedeniyle kurulmadı); `deny.toml` hazır, CI'da `cargo-deny-action` çalışır. Yerelde doğrulanmadı.
- **E-3 — OpenAPI (utoipa) üretimi yapılmadı.** SPEC "client'ı OpenAPI'den üret" diyor; web istemcisi el yazması (`web/src/api.ts`, `types.ts`). utoipa bağımlılığı kaldırıldı. Bkz. faz-1.md "yapılamayanlar".
- **E-4 — Yeni spec dosyası diskte güncellenmemişti** (eski sürüm okundu); değişiklikler yalnızca kullanıcının mesajındaki özetten uygulandı (ADR-0000).
- **E-5 — MinIO imajı çekilemedi** (bu ortam): varsayılan compose yerel volume'a alındı, MinIO `s3` profiline (ADR-0020).

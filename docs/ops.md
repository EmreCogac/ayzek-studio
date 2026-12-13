# İşletim notları

## Yedekleme
- **Veritabanı:** `docker compose exec -T postgres pg_dump -U ayzek -d ayzek --clean --if-exists > ayzek-yedek.sql` (içinde kullanıcılar, şifreli sağlayıcı anahtarları, rıza kayıtları var; güvenli saklayın).
- **Medya:** MinIO `miniodata` volume'u (ya da `mc mirror local/ayzek yedek/`).
- **`APP_MASTER_KEY`** ayrıca yedeklenmeli; olmadan DB yedeği içindeki sağlayıcı anahtarları çözülemez.

## Geri yükleme
`docker compose up -d postgres` → `psql ... < ayzek-yedek.sql` → `docker compose up -d`.

## Sorun giderme
- `/readyz` 503: DB erişimi/migration. `docker compose logs migrate`.
- İşler `submitting`'de takılı: worker çalışıyor mu? Kuyruk durumu: *Yönetim → Denetim* sayfası ya da `GET /api/admin/queue`. `reconcile` görevi 2 dk sonra `submit_unknown` ile kapatır (çift ücreti önlemek için otomatik yeniden gönderim yoktur).
- Webhook gelmiyor: `PUBLIC_BASE_URL` boşsa beklenen davranış; poller sonucu 2→30 sn aralıkla alır.
- Sağlayıcı bakiyesi düşük: *Maliyet* sayfasında kırmızı rozet; eşik *Yönetim → Ayarlar*.

## Güvenlik özeti
Parolalar argon2id; JWT 15 dk + rotasyonlu refresh (HttpOnly cookie, yeniden kullanımda aile iptali); API key'ler yalnızca hash'li; sağlayıcı anahtarları AES-256-GCM; yükleme magic-bytes doğrulamalı; URL'den içe aktarma/aynalama SSRF korumalı; ffmpeg yalnızca argüman listesiyle.

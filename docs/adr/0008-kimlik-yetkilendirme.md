# ADR-0008: Kimlik, roller, API key ve oturum (tek organizasyon)

- Durum: Kabul edildi (ADR-0000 ile revize) · Tarih: 2026-12-02

## Karar
- **Tek organizasyon:** `organization` tablosunda tek satır (`id = 1`). Tenant/membership yok. Roller `users.role ∈ {owner, admin, member}`.
- **Kurulum:** hiç kullanıcı yokken `POST /api/auth/setup {email,password,org_name}` **ilk kullanıcıyı owner** yapar; kullanıcı varsa `409`. Diğerleri `POST /api/users/invite` (owner/admin) → tek kullanımlık, süreli davet token'ı (hash'li) → `POST /api/auth/accept-invite`. **Açık kayıt yok. Platform-admin bayrağı yok** (yönetim = owner/admin rolü).
- **Yetki matrisi:** member: kendi job/asset/avatar/proje; owner/admin: hepsi + kullanıcı/davet, sağlayıcı key'leri, registry yönetimi, bütçe/onay, rapor; owner: ayrıca owner devri ve organizasyon ayarları. Kaynaklar "organizasyonun" olduğu için member **tüm** katalogu ve organizasyon asset'lerini görür; job/asset listesi varsayılan "benim", `?scope=all` owner/admin.
- **Parola:** argon2id. **Oturum:** access JWT (15 dk, `sub, role, jti`) + rotasyonlu opak refresh (DB'de hash, `family_id` ile yeniden kullanım tespiti); refresh `HttpOnly; SameSite=Strict` cookie, access bellekte. SSE için 60 sn'lik tek kullanımlık bilet (ADR-0013).
- **Platform API key'leri:** `ayzek_<prefix8>_<secret>`, `SHA-256` hash'li, scope'lu, kullanıcıya bağlı. `Authorization: Bearer`.
- **Rate limit:** bellek içi (kullanıcı/anahtar bazlı), tek sunucu varsayımı. **CORS** varsayılan kapalı (aynı origin).
- **Denetim:** `audit_log` (giriş, davet, rol, key, onay/ret, bütçe, kalıcı silme, rıza).

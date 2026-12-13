# ADR-0021: Tek seferlik eski kayıt aktarımı; worker'ın sağlayıcı anahtarını DB'den yenilemesi

- Durum: Kabul edildi · Tarih: 2026-12-02

## Bağlam
1. ADR-0000 K-2 "legacy veri taşıma yok" demişti; kullanıcı sonradan eski 10 üretim kaydının galeride görünmesini istedi.
2. Canlı denemede panelden girilen anahtar **worker'a ulaşmadı**: `api` ve `worker` ayrı süreçtir, anahtar yalnızca açılışta okunuyordu; katalog "0 model" kaldı.
3. `cdn.muapi.ai` `User-Agent` başlığı olmayan istekleri `403` ile reddediyor; aynalama istemcisi UA göndermiyordu.

## Karar
- `ayzek-app --role import-legacy --legacy-sql <pg_dump.sql>`: yalnızca `"Creation"` satırlarını (prompt, model, parametreler, çıktı URL'si) `mirroring` durumunda job olarak ekler; mevcut worker çıktıyı kendi depomuza aynalar. Kullanıcı/parola/anahtar **taşınmaz**. Tekrar çalıştırmak güvenlidir (`idempotency_key = legacy:<id>`). Bu, K-2'nin dar bir istisnasıdır.
- Her iki süreç `provider_credentials` tablosunu 10 sn'de bir izler (`updated_at` değişince uygular, silinince env anahtarına döner).
- SSRF korumalı istemci `User-Agent: ayzek-studio/<sürüm>` gönderir (regresyon testi: `fetch_sends_a_user_agent`).

## Sonuçlar
+ Panelden girilen anahtar en geç ~10 sn içinde worker'da etkin olur; yeniden başlatma gerekmez.
− İçe aktarma, CDN'deki URL'ler duruyorsa çalışır; silinmişse job `mirror_failed` olur (URL `result` içinde kalır).

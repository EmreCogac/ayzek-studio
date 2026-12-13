# ADR-0010: Şema güdümlü form ve sunucu doğrulaması

- Durum: Önerildi · Tarih: 2026-12-02
- **Revize (ADR-0000):** `tenant_id`, kredi/cüzdan/ledger ve BYOK kavramları kaldırıldı (tek organizasyon, USD maliyet kaydı — ADR-0007). Metindeki ilgili ifadeleri bu notla okuyun.

## Bağlam
SPEC 2.5: frontend formu `input_schema`'dan üretir; sunucu `jsonschema` ile doğrular; medya alanları sağlayıcıya yüklenir; canlı fiyat; popüler modeller için YAML UI override.
Canlı şema standart değil (ADR-0003) → form ve doğrulama **normalize edilmiş `FormSchema`** üzerinde çalışır.

## Karar

### 10.1 Alan türü → bileşen eşlemesi (frontend, `web/src/schema-form/`)
| FormSchema | Bileşen |
|---|---|
| `string` + `enum` | segment (≤5 değer) / select |
| `boolean` | toggle |
| `integer`/`number` + `minimum/maximum` | slider + sayı girişi (`multipleOf` → step) |
| `string` (uzun / `prompt`, `text`) | çok satırlı metin, `examples[0]` placeholder, ✨ prompt iyileştirici düğmesi (Faz 4) |
| `x-field=image|video|audio` | **MediaPicker**: yükle / geçmişten seç / (ses) mikrofon / (görsel) kamera / **önceki üretimden** / son kare |
| `x-field=images` veya `array`+`maxItems` | çoklu MediaPicker (sürükle-sırala, `maxItems` sınırı) |
| tanınmayan | JSON/metin alanı (**asla sessizce düşürülmez**) + uyarı rozeti |
- Sıra `x-order`; `default` önceden dolu; `required` işaretli; `title/description` etiket+ipucu.
- **Gelişmiş grup:** UI override yoksa ilk N (≈8) alan görünür, kalanı "Gelişmiş" katlanır.
- **UI override (YAML):** `config/ui-overrides/<model|family>.yml`: `group`, `label_tr`, `hidden`, `order`, `widget`. Registry yüklerken şemaya birleştirir (kod değişmez).
- Canlı fiyat: değer değiştikçe 400 ms debounce ile `POST /api/models/{id}/estimate`; sunucu `hash(model, normalize(input))` ile 60 sn cache'ler; yükleme bitmemiş medya alanı varsa fiyat "tahmin" olarak gösterilir.

### 10.2 Sunucu hattı (`jobs::prepare`)
1. `FormSchema` ile **lenient doğrulama** (`jsonschema`; bilinmeyen alan geçer).
2. Kanonik girdi varsa → `registry::canonical` ile ham alanlara eşle (ADR-0002); çakışmada kullanıcı değeri kazanır.
3. Medya alanları: değer = bizim `asset_id` (URL **değil**). Yetki + tenant + moderasyon durumu kontrol edilir (`blocked` ise red) → sağlayıcıya `upload` (cache'ten) → alan değeri sağlayıcı URL'si olur.
4. `estimate_cost` → rezervasyon (ADR-0007) → job yaz.
5. İstemciden gelen **serbest URL** kabul edilmez (SSRF); yalnızca `asset_id`. URL ile içe aktarma ayrı uç nokta + SSRF korumalı indirici ile asset'e çevrilir.

### 10.3 Önceden doldurma (UX özelliği)
`GET /api/jobs/{id}/form-state` → job'ın ham girdisini **o günkü şema sürümü** ile döner; "Yeniden kullan" bunu güncel şemaya uyarlar (kaybolan alanlar kullanıcıya listelenir). Legacy'deki 50 ms `setTimeout` hilesinin yerini alır.

## Alternatifler
- RJSF (react-jsonschema-form): özel medya widget'ları ve sağlayıcı sapmaları için çok fazla override; kendi ≈600 satırlık renderer'ımız daha az sürpriz. Reddedildi (yeniden değerlendirilebilir).
- Doğrulamayı yalnızca sağlayıcıya bırakmak: kötü hata mesajları, boşa istek, kredi rezervasyonu sonrası hata. Reddedildi.

## Sonuçlar
+ Yeni model/yeni sağlayıcı kod değişmeden forma düşer; UI override yalnızca "iyileştirme"dir.
− Tanınmayan alan türleri için güvenli düşüş (JSON alanı) bir kalite borcu olarak izlenir (envanter testi ADR-0003).

## Doğrulanacaklar
- `field` ipucu değer kümesi (`image|audio|video|images_list|…`) — envanter çıkarılacak.
- `x-order-properties` olmayan modeller var mı (sıra fallback'i: `properties` sırası)?

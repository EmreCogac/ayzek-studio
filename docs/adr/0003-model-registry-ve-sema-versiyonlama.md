# ADR-0003: Model registry, şema normalizasyonu ve versiyonlama

- Durum: Önerildi · Tarih: 2026-12-02

## Bağlam
SPEC 2.4–2.5: katalog periyodik senkronize edilecek, şema versiyonlanacak, formlar şemadan üretilecek, doğrulama `jsonschema` ile yapılacak.
Canlı inceleme (bkz. adr/README) şunu gösterdi: muapi `input_schema` **standart JSON Schema değil**:

```jsonc
// GET /api/v1/models/grok-imagine-video-1-5-image-to-video  → input_schema.schemas.input_data
{ "x-order-properties": ["prompt","image_url","last_image","aspect_ratio","resolution","duration","generate_audio"],
  "required": ["image_url"],
  "properties": {
    "image_url": { "type":"string", "field":"image", "title":"Image URL", ... },
    "duration":  { "type":"int", "minValue":1, "maxValue":15, "step":1, "default":8 },   // "int", minValue/maxValue
    "resolution":{ "type":"string", "enum":["480p","720p","1080p"], "default":"480p" } } }
```
`"type":"int"` geçerli bir JSON Schema tipi değildir; `jsonschema` crate'i şemayı reddeder.

## Karar

### 3.1 İki katmanlı şema
1. **`raw_schema`** (sağlayıcının verdiği, değişmeden saklanır, hash'i alınır).
2. **`FormSchema`** (bizim normalize ettiğimiz iç temsil): gerçek JSON Schema (draft 2020-12 alt kümesi) + UI meta alanları
   (`x-order`, `x-field` [`image|images|video|audio|…`], `x-canonical-role`, `x-group`). Normalizasyon `Provider` crate'inin `normalize_schema()` fonksiyonunda
   (sağlayıcıya özgü) yapılır: `int→integer`, `minValue/maxValue→minimum/maximum`, `step→multipleOf`, `images_list`+`maxItems`, vb.
3. Doğrulama **lenient**: `required`, tip, `enum`, aralık doğrulanır; bilinmeyen alanlar **reddedilmez** (sağlayıcı yeni alan eklemiş olabilir).

### 3.2 Senkronizasyon
- Worker'da periyodik `sync_catalog` görevi (varsayılan 6 saat) + admin "şimdi senkronize et".
- Adımlar: `list_models()` (tek istek, ~680 KB; **anahtarsız çalışır**) → her kaydın `list_hash`'i hesapla → yeni/değişen modeller için `fetch_model()` (eşzamanlılık 8, jitter'lı backoff)
  → `raw_schema` hash'i değiştiyse **yeni `model_schema_versions` satırı** + okunabilir diff'i log'a yaz.
- `list_hash` yalnızca liste alanlarını kapsar (cost, input_fields, required_fields...). Şema ayrıntısı değişip liste değişmeyebileceği için tüm modeller **haftada bir** ve "force" ile yeniden çekilir.
- Katalogdan kaybolan/`is_enabled=0` modeller **silinmez**, `removed_at`/`is_enabled_upstream=false` işaretlenir; eski `jobs.schema_version_id` geçerli kalır.
- `is_coming_soon` modeller listelenir ama gönderilemez (UI'da pasif rozet). "Tüm modeller listelensin" kabul kriteri **tüm 878 kayıt** olarak yorumlanır, varsayılan görünüm gizli/coming-soon hariç.

### 3.3 Kalite katmanı (best | balanced | fast | budget)
Katalog `/models` yanıtında yok. OpenAPI operasyon özetlerinde yalnızca bir kısmında "`ad (balanced)`" biçiminde var (≈560/1451 op). Çıkarım sırası:
1. `openapi.json` özetindeki parantez etiketi (sync sırasında `GET /openapi.json` ~2.7 MB çekilir),
2. ad sezgisi (`pro|ultra|master→best`, `turbo|fast|schnell|klein→fast`, `standard|dev→balanced`, …),
3. `config/model-overrides/*.yml` içinde elle tanım,
4. yoksa `unknown` (filtrede "Belirsiz").
Kaynak `quality_tier_source` olarak saklanır (denetlenebilirlik).

### 3.4 Capability çıkarımı (ADR-0002 ile bağlantılı)
Sıra: kategori → `input_fields` desenleri → YAML override. `talking_avatar` adayı sezgisi (`audio_url`+`image_url`) **yeterli değil**:
canlı katalogda `heygen-avatar-6` kategorisi `Audio to Video` ve zorunlu alan listesi **boş**; `omnihuman-2-0` zorunlu `image_url`+`audio_url`. Bilinen aileler için YAML şart.
Çıkarım sonucu `provider_models.capabilities` + `capability_traits`; **admin panelde kategori/capability düzeltilebilir** (`model_admin_settings`).

### 3.5 Admin ayarları ayrı tabloda
Gizle/göster, görünen ad, kategori düzeltme, varsayılan yap, fiyat çarpanı → `model_admin_settings` (senkronizasyon bu tabloya **yazmaz**), böylece sync admin kararlarını ezmez.

## Alternatifler
- Ham şemayı doğrudan `jsonschema`'ya vermek: canlı veride çöker. Reddedildi.
- Şemayı sadece çağrı anında çekmek (sync'siz): filtreleme/arama/fiyat gösterimi imkansız. Reddedildi.
- Tüm 878 şemayı her sync'te çekmek: ~878 istek/6 saat gereksiz yük. Reddedildi (hash + haftalık tam tarama).

## Sonuçlar
+ Yeni sağlayıcı kendi ham şemasını `FormSchema`'ya normalize eden tek fonksiyonu yazarak aynı UI'ı kazanır.
− Normalizasyon sağlayıcı davranışına bağımlı → fixture + sözleşme testi (canlı katalogdan tüm `type` değerlerinin envanteri testi: bilinmeyen tip görülürse CI uyarır).

## Doğrulanacaklar
- Tüm 878 modeldeki `type`/`field`/`format` değer envanteri (Faz 1 Gün 1; normalizasyon tablosu bundan çıkar).
- Şemada `enum` dışı sayı aralıkları (`minValue/maxValue`) her modelde aynı adlarla mı?

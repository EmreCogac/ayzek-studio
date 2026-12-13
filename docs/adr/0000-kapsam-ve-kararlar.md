# ADR-0000: Kapsam değişikliği ve onaylanan kararlar

- Durum: **Kabul edildi** · Tarih: 2026-12-02

## Bağlam
Ön ADR seti (tenant/kredi/BYOK içeren) incelendi; sahibi spec'i değiştirdi ve K-kararlarını verdi. Not: bu çalışma başlarken eski deponun `docs/spec.md` dosyası **hâlâ eski sürümdeydi**
(multi-tenant + billing); yeni sürümün içeriği yalnızca sahibin mesajındaki özetten alındı. Yeni spec dosyası eklenince tutarsızlık varsa bu ADR güncellenir.

## Kararlar
| Kod | Karar | Sonuç |
|---|---|---|
| Spec Δ | Multi-tenant, kredi/cüzdan/ödeme **kaldırıldı**; her kurulum **tek organizasyon**. `billing` crate'i yerine **`costs`** (USD maliyet kaydı, raporlar, bütçe limitleri, onay eşiği). 13. bölüm: lisans, SPDX, CLA, cargo-deny | ADR-0007, ADR-0018 |
| K-1 | Legacy taşınmaz; yeni proje **ayrı repoda** (temiz geçmiş). Legacy salt-okunur referans | Bu repo; ADR-0017 |
| K-2 | Legacy verisi taşınmaz | — |
| K-3 | Açık kayıt yok; kurulumdaki **ilk kullanıcı owner**, diğerleri davetle; platform-admin bayrağı yok | ADR-0008 |
| K-4/K-5 | Geçersiz (kredi yok). Maliyet USD; sağlayıcı anahtarları kurulumun kendi anahtarları | ADR-0007, ADR-0009 |
| K-6 | Rıza kaydı + "avatarı/sesi kalıcı sil" yazılır; aydınlatma/açık rıza metinleri yapılandırılabilir, şimdilik placeholder | ADR-0015 |
| K-7 | `PUBLIC_BASE_URL` env'den; boşsa webhook gönderilmez, sistem yalnızca poller ile çalışır | ADR-0005 |
| K-8 | Eski anahtarlara dokunulmaz | — |
| K-9 | İkinci sağlayıcı fal.ai, Faz 4'te iskelet | plan |
| Lisans | PolyForm Noncommercial 1.0.0 | ADR-0018 |
| Önceki sapmalar | Şema normalizasyonu, yalnız `?webhook=`, probe/thumbnail `media`'da, LLM çekirdeği Faz 3'e, Provider trait çekirdek+uzantı | ADR-0001/0002/0003/0005 |

## Çalışma kuralları (sahibin talimatı)
- Hiçbir harici sağlayıcıya **gerçek istek yok** (sandbox dahil). Davranış spec + legacy kod + daha önce okunan canlı OpenAPI'den türetilir; testler `providers/mock` + `wiremock`. Canlıda doğrulanacaklar `docs/progress/canli-dogrulanacaklar.md`'de.
- Her faz ayrı branch (`faz-1`…`faz-4`, her biri öncekinden); `main`'e push/merge yok.
- Belirsizlikte en makul seçim + kısa ADR + devam.

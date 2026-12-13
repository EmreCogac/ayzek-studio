# Eski Proje (Legacy) — Ekran/Akış Envanteri ve Korunacak UX Davranışları

Kaynak: repo kökündeki Next.js uygulaması (`src/`). **`legacy/` klasörü henüz yok** (ADR-0017 — taşıma onay bekliyor). Kod taşınmayacak, **davranış** taşınacak.
Dosya:satır referansları mevcut kök yerleşimine göredir.

## A. Mevcut ekranlar ve akışlar

### Ekranlar
| Rota | Dosya | Ne yapar |
|---|---|---|
| `/login` | `src/app/login/page.js` | E-posta/"Kullanıcı adı" + parola formu; tek yönetici (`.env`: `ADMIN_EMAIL/ADMIN_PASSWORD`); hatada toast "Kullanıcı adı veya parola hatalı". Giriş yapmışsa `next`'e yönlendirir. |
| `/` **Çalışma Alanı** | `src/app/page.js` | Sohbet benzeri yerleşim: **sol yan panel = Geçmiş**, orta = seçili üretimin "mesaj" görünümü, alt = **komut çubuğu** (görsel yükle, prompt, model seçici, parametre menüleri, maliyet rozeti, gönder oku). Girişsiz kullanıcı `/login`'e atılır. |
| `/gallery` **Üretimlerim** | `src/app/gallery/page.js` | Kart ızgarası (3:4, sessiz otomatik oynayan döngü önizleme), kart üstünde hover'da prompt + oran; kart → tam ekran **ayrıntı modalı** (video + prompt, model, oran, süre, çözünürlük, kaynak görseller, "Videoyu İndir"). Boş durumda "Galeri boş → Üretmeye Başla". |
| Model seçici (modal) | `page.js:784-865` | 4 model kartı (ad, açıklama, parametre adları, "MODEL" rozeti), seçili kart vurgulu; arama kutusu **var ama işlevsiz**. |
| Navbar | `src/components/Navbar.js` | Marka adı, "Çalışma Alanı"/"Galeri" bağlantıları, tema düğmesi, **API anahtarı** rozeti/modalı, **kredi rozeti** ($ ikonu + sayı veya "∞ (API Key)"), profil menüsü (e-posta, API anahtarı yönet, çıkış). Mobilde hamburger. |
| Kullanılmayan | `Footer.js`, `FloatingToolbar.jsx` ("Talking Actors / Video / Image / See more") | Bağlanmamış; avatar/aktör niyetinin izi. |

### Uçtan uca akışlar
1. **Giriş:** form → `signIn` → `/` ; oturum JWT 7 gün.
2. **Üretim:** (a) 1–7 referans görsel yükle (çoklu seçim, paralel yükleme, küçük önizleme, hover'da sil, her biri `uploading → ready/error`) → (b) prompt yaz → (c) model + parametreler → (d) maliyeti gör → (e) oka bas → sunucu krediyi kontrol eder, sağlayıcıya gönderir, kayıt açar → yan panelde "işleniyor" satırı ve sağ alanda "Üretiliyor…" kartı.
3. **Durum takibi:** aktif kayıt varken istemci **4 sn'de bir** listeyi yeniler; sunucu da liste/ayrıntı çağrısında sağlayıcıdan durumu çeker (webhook gelmezse yedek). Webhook (`?token=` gizli anahtarıyla) tamamlanınca kaydı günceller.
4. **Geçmiş:** yeni→eski liste, durum ikonu (dönen / kırmızı hata / video), tarih (`tr-TR`), seçince sağda mesaj görünümü, çöp kutusuyla silme (onay `confirm`), "Yeni üretim" düğmesi, mobilde çekmece.
5. **Yeniden kullan:** seçili üretimden prompt + model + ayarları komut çubuğuna geri doldurur.
6. **Özel API anahtarı (BYOK):** modalda kaydet/kaldır; varsa üretim **kredi düşmeden** kendi anahtarıyla; rozet "∞ (API Key)".
7. **Tema:** koyu varsayılan, `localStorage` ile kalıcı açık/koyu.
8. **Hata gösterimi:** sağlayıcı hata detayı sadeleştirilip (payload/token sızdırmadan) kullanıcıya iletilir; başarısız kayıt kartında hata metni.

## B. Korunacak UX davranışları (yeni sistemde **birebir hedef**)

| # | Davranış | Legacy kaynağı | Yeni sistemde karşılığı |
|---|---|---|---|
| U1 | **Tek ekranda üret**: yan panelde geçmiş + ortada sonuç + altta komut çubuğu; yeni kullanıcı için ek öğrenme yok | `page.js:435-781` | `web/pages/Workspace` (ADR-0011); şema-formun "hızlı mod" yerleşimi bu çubuk |
| U2 | Komut çubuğunda **model seçici + parametreler satır içi** (dropdown / kaydırıcı açılır menü), seçili model adı placeholder'da | `CustomDropdown`, `RangeParameter` | Şema güdümlü alanların ilk 4–5'i çubukta, kalanı "Gelişmiş" (ADR-0010) |
| U3 | **Canlı maliyet rozeti** gönder düğmesinin yanında | `page.js:761-766` | `CostBadge` + `estimate_cost` (artık gerçek teklif, tablo değil) |
| U4 | Model değişince parametreler **varsayılana** döner | `page.js:278-286` | Şema `default`'ları |
| U5 | **Referans görsel yükleme**: 1–N, çoklu seçim, paralel, yüklenirken soluk + spinner, hover'da sil, "bekleyin"/"hatalı görseli silin" uyarıları | `handleImageUpload`, `handleGenerate` | `MediaPicker`/`MediaList` (limit artık şemadan `maxItems`) |
| U6 | **Gönderince** kutu temizlenir, yeni üretim seçilir ve hemen "Üretiliyor…" kartı görünür; gönder düğmesi üretim sırasında spinner/pasif | `page.js:393-395,770-778` | Optimistik job kartı + SSE |
| U7 | **Geçmiş yan paneli**: durum ikonu, kısaltılmış prompt, `tr-TR` tarih, hover'da çöp kutusu, onaylı silme, boş durum metni, "Yeni üretim" | `page.js:444-510` | Aynı; silme artık soft-delete + geri alma toast'ı |
| U8 | **Mesaj görünümü**: sağda kullanıcı balonu (girdi küçük görselleri + prompt + chip'ler: model/oran/çözünürlük/süre/mod), solda sonuç; sonuç kutusu **seçilen en/boy oranında** | `page.js:531-603` | Aynı; chip'ler artık seçilen ham alanlardan |
| U9 | **"Yeniden kullan"** düğmesi (prompt+model+ayarlar) | `reuseCreation` | `GET /jobs/{id}/form-state` (ADR-0010 §10.3) — kaybolan alan uyarısıyla |
| U10 | Aktif iş sırasında **otomatik yenileme** (4 sn) | `page.js:244-250` | SSE; kopunca 4 sn yoklama yedeği (ADR-0013) |
| U11 | **Galeri**: sessiz otomatik oynayan kare önizleme, hover'da prompt/oran, tıkla → ayrıntı modalı (video, prompt, model, oran, süre, çözünürlük, kaynak görseller), **indir** | `gallery/page.js` | Aynı; indirme **kendi storage'ımızdan** imzalı URL (sağlayıcı URL'si ölmez) |
| U12 | **Başarısız iş** kartında net hata metni | `page.js:582-589` | Aynı + "Yeniden dene" ve kredi iade bilgisi |
| U13 | **Kredi rozeti** navbar'da; BYOK varsa "∞" | `Navbar.js:157-163` | Rozet = kullanılabilir bakiye (rezerve düşülmüş); BYOK davranışı K-5'e bağlı |
| U14 | **Özel API anahtarı** ekle/kaldır modalı; anahtar tekrar gösterilmez | `Navbar.js`, `api/user/apikey` | `Settings → Sağlayıcı anahtarları` (maskeli, `last4`) |
| U15 | **Koyu/açık tema**, koyu varsayılan, hatırlanır; FOUC engelleme betiği | `layout.js:36-40`, `ThemeToggle.js` | Aynı (inline betik `index.html`'de) |
| U16 | **Türkçe arayüz** (tarih `tr-TR`, metinler) | tüm UI | `i18n tr` varsayılan |
| U17 | **Girişsizse `/login`'e yönlendirme**; giriş sonrası kaldığı yere (`callbackUrl/next`) dönüş | `page.js:219-221`, `login/page.js` | Router koruması + `?next=` |
| U18 | **Kapalı kayıt**: yalnızca yönetici hesabı; env boşsa kimse giriş yapamaz | `auth.js` | Davetle/admin ile kullanıcı ekleme (ADR-0008); açık kayıt bayrakla |
| U19 | **Mobil uyum**: yan panel çekmece, hamburger menü, dokunmatik dostu | `page.js:438-443,515-521` | Aynı kırılım noktaları |
| U20 | **Webhook gizli anahtarı** olmadan webhook kabul edilmez; hata ayrıntısı istemciye **sızdırılmaz** | `webhook/route.js`, `generate/route.js:112-122` | ADR-0005 (HMAC token + poll ile doğrulama), hata kodları |

## C. Bilerek **değiştirilecek** davranışlar (SPEC gereği)
| Legacy | Yeni | Neden |
|---|---|---|
| 4 model **koda gömülü** (endpoint, parametre, fiyat) | Katalog + şema güdümlü | SPEC 0/2 |
| Maliyet formülü `page.js` **ve** `generate/route.js`'te kopya sabitler (grok 5/10 kr/sn; veo 500/650/740; happy-horse 36; seedance 50) | `estimate_cost` + fiyat kuralları | Gerçek fiyat; tek kaynak |
| Kredi **submit sonrası** düşülür (yarış durumu: iki eşzamanlı istek bakiyeyi aşar) | Rezerve → yakala → iade, aynı transaction | ADR-0007 |
| Sonuç URL'si sağlayıcıya ait, **≈1 saatte ölür** | Kendi storage'ımıza aynalama | ADR-0006 |
| Liste isteği her aktif kayıt için sağlayıcıyı sorgular (N dış çağrı/yenileme) | Yalnızca worker sorgular | ADR-0013 |
| Webhook gövdesine **güvenir** (imza yok) | Her zaman `GET result` ile doğrula | ADR-0005 |
| Webhook `webhook_url` **gövde alanı**yla verilir (canlı OpenAPI'de yok) | `?webhook=` query | ADR-0005 |
| Özel API anahtarı **düz metin** + oturuma/JWT'ye konur + istemciye döner | AES-GCM, asla geri dönmez | ADR-0009 |
| Yalnızca görselden video; en az 1 görsel zorunlu (`generate` 400) | Şemadaki `required` alanlar belirler (T2V, T2I, ses, …) | SPEC 2.5 |
| Referans görsellere prompt'ta `@image1…` ile atıf (README) — **kod bunu işlemiyor** | Şema `description`/model bilgisine göre; Faz 4 prompt iyileştirici | S-D |

## D. Legacy hata/borç listesi (taşınmayacak kusurlar)
| # | Bulgu | Yer |
|---|---|---|
| L1 | `FiAlertCircle` **import edilmemiş** → başarısız bir kayıt görününce Çalışma Alanı `ReferenceError` ile çöker | `page.js:485,584` (import listesi `page.js:4-20`) |
| L2 | Galeride başarısız kart arka planı `bg-rose-500`, metin/ikon `text-rose-500` → **görünmez** | `gallery/page.js:116-119` |
| L3 | Model arama kutusu bağlı değil | `page.js:803-808` |
| L4 | `reuseCreation` içinde 50 ms `setTimeout` yarışı | `page.js:423` |
| L5 | `inputImages` ayrıştırma kodu 2 yerde kopya; DB'de JSON metin | `creations/route.js`, `[id]/route.js` |
| L6 | Gönderimde hem `images_list` hem `image_url` gönderilir ("bazı modeller istiyor"); modele özgü eşleme yok | `generate/route.js:91-97` |
| L7 | `Grok` "spicy" modu içerik politikası/moderasyon tasarımıyla çelişebilir | `page.js:41` |
| L8 | README, kodda **olmayan** Stripe/Google girişi/fiyat sayfası/`10 ücretsiz kredi` anlatıyor; gerçek: tek yönetici, 1.000.000 kredi | `README.md` vs `auth.js:73` |
| L9 | `config.js` `MUAPIAPP_API_KEY` okur ama kod `UGC_API_KEY` kullanır; kullanılmayan `config.ai` | `lib/config.js` |
| L10 | Kayıt silinince sağlayıcıdaki medya silinmez, kredi iade edilmez; iptal akışı yok | `creations/[id]` |
| L11 | `docker-compose.override.yml` ve `.env` yerel; `deploy/`, `backup/ugc-yedek.sql` (kullanıcı verisi + anahtarlar) diskte | kök |

## E. Parite kontrol listesi (Faz 1 UI kabulü)
Yeni Çalışma Alanı şu senaryoyu legacy ile **aynı adımlarda** tamamlamalı: giriş → görsel yükle → prompt → model seç → ayarlar → maliyeti gör → gönder → geçmişte "işleniyor" → bitince videoyu oynat → galeriden aç → indir → yeniden kullan → sil → tema değiştir → çıkış. (Playwright testi `web/e2e/legacy-parity.spec.ts`.)

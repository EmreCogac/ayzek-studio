# Faz 2 — Sahne Editörü (branch `faz-2`, `faz-1`'den dallandı)

## Yapılanlar
- **`media` render hattı** ([ADR-0012](../adr/0012-medya-pipeline-ffmpeg.md)):
  - `offsets.rs` — xfade/acrossfade zaman planı **saf fonksiyon** (ms tamsayı), birim + **proptest** (toplam = Σ sahne − Σ geçiş; ofsetler monoton; geçiş komşuların yarısıyla sınırlı).
  - `spec.rs` — render girdi modeli + **doğrulama**: geçiş whitelist'i (14 tür), aralıklar (hız 0.5–2×, geçiş 200–1500 ms, ses 0–2, oran/sığdırma/çözünürlük/fps whitelist, renk `RRGGBB`), kullanıcı değeri ffmpeg'e yalnızca doğrulanmış gider.
  - `render.rs` — her sahne **normalize** (trim → reverse → hız (`setpts` + `atempo`) → scale + `pad-blur|pad-color|crop` → `fps=30` → `yuv420p` → `setsar=1`; ses `aresample=48000` stereo; sessiz klibe `anullsrc`), sonra tüm geçişler `none` ise **concat demuxer `-c copy`**, değilse `xfade`+`acrossfade` (kesmeler `duration=0` xfade + ses `concat`), müzik (`amix`, **ducking** `sidechaincompress`, `afade`), **metin** (`drawtext textfile=…:expansion=none`, yazı tipi ile) ve **logo** katmanı, `-progress pipe:1` ilerlemesi; çıktı `libx264 veryfast crf20 +faststart`, AAC 192k; önizleme 480p `ultrafast`.
  - Golden testler (klipler `lavfi` ile testte üretilir): **3 klip, farklı oranlar (16:9 / 9:16 / 1:1), biri sessiz, `dissolve` + `slideleft` → 10.5 sn ±0.1**, tüm-kesme concat-copy, trim/hız/ters, 4 oran × 3 sığdırma tam piksel boyutu, müzik fade/ducking, metin katmanı, geçersiz girdiler.
- **`jobs::editor`:** proje modeli (`ProjectDoc`) + tek-transaction kayıt + erişim kontrolü, **render job'u** (`kind=render`, yerel; maliyet kaydı yok; ilerleme `job_events` → SSE; çıktı `assets(edit_render)` → tekrar sahne olabilir; çıktı eksik/silinmiş kaynakta temiz hata `asset_missing`), kaybolmuş render görevleri için `reconcile`.
- **Üretim aksiyonları** (capability + özellik ile registry'den model seçimi, model adı gömülü değil):
  - **Son kareden devam et** — `-sseof -0.1 -frames:v 1` ile kare → `derived` asset + önerilen I2V modeli + formdaki görsel alanı (`image_url`/`images_list` eşlemesi registry'den).
  - **İki kare arası üret** — `ImageToVideo` + `last_frame` özelliği olan model (özelliği olmayan model açıkça seçilse reddedilir).
  - **Uzat** — `VideoExtend` capability'si.
- **API:** `/api/edit-projects` (CRUD, `PUT` ile tam belge, `render`, `renders`), `/api/assets/{id}/last-frame`, `/api/actions/{between-frames,extend}`; sahiplik/erişim testli (başkasının projesi/asset'i 404/400).
- **Web:** Editör (proje listesi; sahne kartları: kırp/hız/ses/sessiz/ters/sıralama, sahneler arası **14 geçiş + süre**; çıktı oran/sığdırma/çözünürlük; müzik fade/ducking; metin ve logo katmanı; otomatik kayıt; canlı toplam süre (sunucuyla aynı formül, vitest); önizleme/final render + ilerleme çubuğu; render geçmişi + oynatma), Galeri'de **Son kareden devam et / Uzat / Editöre ekle**, "İki kare arası" paneli.
- Migration `0002_editor.sql`; Dockerfile'a `fonts-dejavu-core` (+`FONT_FILE`).

## Kabul kriterleri ↔ test
| SPEC (Faz 2) | Test |
|---|---|
| 3 klip, farklı oran, biri sessiz, dissolve + slideleft | `media/tests/golden.rs::three_mixed_aspect_clips_one_silent_with_dissolve_and_slideleft`; uçtan uca `jobs/tests/editor.rs::render_job_composes_scenes…`, `api::scene_editor_project_render…` |
| Süre = toplam − geçişler (±0.1 sn) | aynı testler (10.5 s / 5.0 s) + `offsets` proptest |
| Son kareden devam et | `editor.rs::continue_from_last_frame_prefills_form_and_generation_works` |
| İki kare arası üret | `editor.rs::between_frames_picks_a_last_frame_capable_model_only` |
| Uzat | `editor.rs::extend_uses_video_extend_capability` |
| Render sonucu tekrar sahne | `render_job_composes…` (ikinci projede önceki render sahne olarak) |

## Kapı
`cargo fmt --check` ✔ · `clippy --workspace --all-targets -D warnings` ✔ · `cargo test --workspace` **152 test, 0 hata** (mock + wiremock + gerçek ffmpeg/Postgres) ✔ · web `npm test` (7) + `npm run build` ✔ · `check-spdx.sh` ✔ · `docker compose up -d --build` ✔ (aşağı).

## Yapılamayanlar / ertelenenler
- **Otomatik altyazı** (`SpeechToText` / ai-captions): yok — STT bir sağlayıcı job'ı gerektirir; Faz 3 (flow'lar) ya da sonrası. Metin katmanı elle girilir.
- Timeline bileşeni yerine **sahne kartı listesi** (sürükle-bırak sıralama yok, ↑/↓ düğmeleri); büyük projeler için canvas timeline ileriye bırakıldı.
- Render yalnız CPU `libx264`; eşzamanlı render sayısı `RENDER_CONCURRENCY` (varsayılan 1).
- Birleştirmede aynı anda tek `-filter_complex`; çok uzun/çok sahneli projelerde (≈60 sahne sınırı) bellek tüketimi ölçülmedi.
- `reverse` tüm klibi belleğe alır (kısa klipler için uygun; uzun klipte yüksek bellek).
- Debian ffmpeg 5.1 (imaj) ile golden testler çalıştırılmadı (Windows ffmpeg 9.0.1 ile geçti) — bkz. canli-dogrulanacaklar C2.

## Canlıda test edilecekler
`canli-dogrulanacaklar.md` — C1/C2; ek olarak: gerçek bir `last_image` destekli modelde "iki kare arası" (alan eşlemesi `last_image`), `grok-imagine-extend` ile "Uzat" (alan adları `video_url`/`duration`), imajdaki ffmpeg ile aynı render.

## docker compose doğrulaması (Faz 2 sonu)
`docker compose up -d --build` ile `postgres`, `migrate` (tamamlandı, migration **2**), `api`, `worker` ayağa kalktı (sağlayıcı anahtarı **boş**, `PUBLIC_BASE_URL` boş):
- `GET /healthz` → **200**, `GET /readyz` → **200** (`{"migration":2,"status":"ready"}`).
- `/`, `/setup`, `/login`, `/editor`, `/editor/<id>` → 200 (SPA); JS paketinde "İlk Kurulum" ekranı ve "Sahne Editörü" (Son kareden devam et, Önizleme) mevcut; `GET /api/auth/status` → `setup_required: true`; kurulum → owner oluşturuldu; `POST /api/edit-projects` (editör API'si) → proje oluştu.
- **muapi'ye istek atılmadı:** worker günlüğü `sağlayıcı anahtarı yok: katalog senkronu atlandı (hiç istek atılmaz)`; `/api/admin/providers` → `configured:false, key.source:"none", models:0`.
- Container içi ffmpeg **5.1.9** ile editör filtre grafikleri çalıştı (canli C2); yazı tipi dosyası mevcut.
- Tarayıcıda görsel (piksel) doğrulama yapılmadı: sayfa içeriği HTTP + paket içeriğiyle doğrulandı. Port: `AYZEK_PORT=18090` (8080 başka bir süreçte kullanımdaydı).
- Düzeltilen sorunlar: MinIO imajları çekilemedi (Docker Hub'dan kaldırılmış / quay 401) → varsayılan yerel volume, MinIO `s3` profili ([ADR-0020](../adr/0020-varsayilan-depolama-yerel-volume.md)); `api/worker` için `pull_policy: never`.

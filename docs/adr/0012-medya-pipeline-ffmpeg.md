# ADR-0012: ffmpeg pipeline, güvenlik ve test

- Durum: Önerildi · Tarih: 2026-12-02

## Bağlam
SPEC 7/10: normalize → xfade/concat → müzik → çıktı; `offset` saf fonksiyon + birim test; ffmpeg'e kullanıcı girdisi yalnızca whitelist+aralık; `tokio::process`, argüman listesi, asla shell string.
Faz 1'de probe/thumbnail/son kare gerekir; birleştirme Faz 2'dedir.

## Karar
- **Süreç çalıştırma:** yalnızca `tokio::process::Command::new("ffmpeg").args([...])`; hiçbir `sh -c`. Argüman **tip güvenli builder**'dan gelir (`FilterGraph`, `Input`, `OutputProfile`); kullanıcı değeri yalnızca sayısal/enum alanlarında, aralık doğrulanmış.
- **Girdi güvenliği:** ffmpeg'e **yalnızca bizim temp dizinindeki yerel dosya yolu** verilir (asla kullanıcı URL'si); `-protocol_whitelist file,pipe`; dosya türü magic bytes ile önceden doğrulanır; metin katmanı (`drawtext`) için kullanıcı metni **dosyadan** (`textfile=`) okutulur (filtre enjeksiyonu yok), font sabit.
- **Kaynak sınırı:** render başına `timeout`, `-threads` ve semafor (eşzamanlı render sayısı config; ev sunucusu CPU'su), temp dizin kotası, işlem bitince temizlik (`TempDir` guard). Konteyner `non-root`, ffmpeg için ağ erişimi gerekmez.
- **Katmanlar (`crates/media`):** `probe.rs` (ffprobe JSON → `MediaInfo`), `thumbnail.rs`, `frames.rs` (son kare: `-sseof -0.1 -frames:v 1`; süre belirsizse `-sseof` yedek yolu), `normalize.rs` (trim→reverse→hız→scale+pad/crop→`fps=30`→`format=yuv420p`→`setsar=1`; ses `aresample=48000` stereo; sessiz klibe `anullsrc`),
  `offsets.rs` (**saf**: `xfade offset_i = Σ(d_k) − Σ(t_k) …`, `acrossfade` süreleri, geçiş süresi > klip süresinin yarısı ise otomatik kırpma kuralı), `xfade.rs`, `concat.rs` (hepsi `none` ise demuxer `-c copy`), `audio_mix.rs` (`amix`, `sidechaincompress`, `afade`), `render.rs` (profil: `libx264 -preset veryfast -crf 20 -pix_fmt yuv420p -movflags +faststart`, AAC 192k; önizleme 480p `ultrafast`), `progress.rs` (`-progress pipe:1` ayrıştırıcı → `job_events`).
- **Atempo zinciri:** 0.5–2× aralığı için tek `atempo` yeter; ancak aralık genişlerse 0.5–2'ye bölen zincir üretici hazır tutulur.
- **Ses yoksa:** `ffprobe` ile ses akışı var mı bakılır; `anullsrc` yalnızca yoksa eklenir.
- **Çıktı:** `assets` satırı `source = edit_render`; tekrar sahne olabilir.

## Test stratejisi
- `offsets.rs`: tablo-güdümlü birim testler + **property test** (toplam süre = Σ klip − Σ geçiş, ±0.1 sn, SPEC kabulü).
- **Golden testler:** örnek klipler repoda binary olmasın diye ffmpeg `lavfi` (`testsrc2`, `sine`) ile **testte üretilir**; çıktı için `ffprobe` metrikleri (süre, boyut, fps, akış sayısı, SAR) karşılaştırılır; ayrıca ilk/son kare PSNR eşiği.
- CI'da ffmpeg sürümü sabit (imajda pinli); farklı sürümlerde `xfade` farklılıkları için sürüm log'lanır.

## Alternatifler
- `ffmpeg-next`/libav bağları: derleme zorluğu, lisans ve çökme riski (FFI). Reddedildi (CLI süreci izole + zaman aşımı kolay).
- GStreamer: SPEC ffmpeg diyor.

## Sonuçlar
+ Filtre grafiği builder'ı birim testlenebilir; shell enjeksiyonu yapısal olarak yok.
− CLI argüman sürüm bağımlılığı; Docker imajında ffmpeg 7.x'e sabitleme gerekir (ADR-0017).

## Doğrulanacaklar
- `xfade` + `acrossfade` + sessiz klip + farklı fps kombinasyonlarının normalize sonrası eşit olduğu (Faz 2 ilk spike).
- Ev sunucusunda donanım hızlandırma yok varsayımı (yalnızca CPU `libx264`).

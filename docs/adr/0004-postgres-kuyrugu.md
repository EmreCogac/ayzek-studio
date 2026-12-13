# ADR-0004: Postgres tabanlı kuyruk — kendi minimal kuyruğumuz

- Durum: Önerildi · Tarih: 2026-12-02

## Bağlam
SPEC 2.1: "Postgres tabanlı job kuyruğu (`FOR UPDATE SKIP LOCKED`) ya da `apalis`. Redis zorunlu olmasın." Kuyruğun ihtiyaçları:
(a) iş durumu değişimi ile **aynı transaction'da** ledger/rezervasyon yazımı, (b) job başına birden çok görev (hazırla+gönder, poll, aynala, flow adımı, render),
(c) çoğul worker prosesi, (d) idempotent tekrar deneme, (e) görev bazlı zamanlama (`run_at`, backoff).

## Karar
`sqlx` üzerinde **kendi küçük kuyruğumuzu** yazarız (`crates/jobs/queue.rs`); `apalis` kullanılmaz.

- Tablo `tasks`: `id, kind, job_id NULL, payload jsonb, run_at, attempts, max_attempts, locked_by, locked_until, state (ready|running|done|dead), last_error, dedupe_key UNIQUE NULL`.
- Alma: `UPDATE tasks SET locked_by=$w, locked_until=now()+$lease, attempts=attempts+1 WHERE id = (SELECT id FROM tasks WHERE state='ready' AND run_at<=now() ORDER BY run_at FOR UPDATE SKIP LOCKED LIMIT 1) RETURNING *`.
- **Lease + heartbeat:** uzun görevler (render) `locked_until`'ı yeniler; süresi dolan görevler `reaper` ile `ready`'ye döner.
- `dedupe_key`: aynı iş için tek bekleyen görev (ör. `poll:{job_id}`); webhook ipucu ile poller çift görev üretmez.
- Görev türleri: `prepare_submit`, `poll`, `mirror`, `flow_step`, `render`, `sync_catalog`, `provider_balance_check`, `purge_media`, `reconcile`.
- Çoklu rol: `--role worker` N eşzamanlı çalıştırıcı (görev türüne göre semafor: `render` için CPU/ffmpeg sınırı, `poll` yüksek).
- Uyandırma: `LISTEN/NOTIFY` (`task_ready`); kaçarsa 1 sn'lik yoklama (kayıp bildirimi sorun olmaz).

## Gerekçe
- (a) maddesi kritik: "rezerve et + job oluştur + ilk görevi kuyruğa at" tek transaction olmalı; üçüncü parti kuyruk (apalis) kendi bağlantı/depo katmanıyla bunu bölebilir.
- Gereksinimler küçük (≈400 satır); bağımlılık ve sürüm riski azalır.

## Alternatifler
- `apalis`: hazır ama `sqlx` sürümü/şema bağlılığı, görev başına `dedupe` ve ledger transaction'ı için sarmalama gerekecek. Reddedildi.
- Redis/RabbitMQ: SPEC'in açık yasağı ("zorunlu olmasın"). Reddedildi.

## Sonuçlar
+ Tek veritabanı, tek yedek; kuyruk durumu SQL ile incelenebilir.
− Ölçek sınırı: tek Postgres'te binlerce görev/sn hedeflenmez; ev sunucusu için yeterli. Eşik aşılırsa `Queue` trait'i arkasında değiştirilebilir (arayüz `jobs::Queue` trait'i olarak tanımlanır).
− Kendi kodumuz → kaos testleri (worker öldürme, lease kaybı) Faz 1 kabul testlerine eklenir.

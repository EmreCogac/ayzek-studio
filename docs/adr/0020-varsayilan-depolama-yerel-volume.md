# ADR-0020: Compose varsayılan depolaması yerel volume; MinIO isteğe bağlı profil

- Durum: Kabul edildi · Tarih: 2026-12-02

## Bağlam
ADR-0006/0017 compose'ta MinIO öngörüyordu. Doğrulama sırasında `minio/minio` ve `minio/mc` imajlarının Docker Hub'dan **kaldırıldığı** (`pull access denied`) ve `quay.io/minio/*` kaynağının bu ortamda `401` döndürdüğü görüldü: varsayılan `docker compose up` MinIO yüzünden **hiç ayağa kalkmıyordu**.

## Karar
- Varsayılan: `STORAGE_BACKEND=local`, `ayzekdata` adlı yerel volume (`/data`), `api` ve `worker` aynı volume'u paylaşır. Medya zaten uygulama üzerinden imzalı `/api/assets/{id}/content` ile (Range destekli) servis edilir; bu yüzden S3 zorunlu değildir.
- MinIO/S3: compose `profiles: ["s3"]` (`quay.io/minio/minio`, `quay.io/minio/mc`); açmak için `.env`'de `STORAGE_BACKEND=s3` + `docker compose --profile s3 up -d`. Harici S3'te `S3_ENDPOINT/S3_BUCKET/S3_ACCESS_KEY/S3_SECRET_KEY` doğrudan verilir.
- `object_store` S3 yolu **canlıda doğrulanmadı** (canli-dogrulanacaklar C1).

## Sonuçlar
+ Tek komutla çalışan varsayılan kurulum; bağımlılık sayısı azalır.
− Yerel volume çok-sunuculu ölçeklemeye uygun değil (api/worker aynı makinede olmalı); büyük ölçek için S3 profili.

# ADR-0018: Lisans, SPDX başlıkları, CLA ve bağımlılık denetimi

- Durum: Kabul edildi · Tarih: 2026-12-02

## Karar
- **Lisans:** PolyForm Noncommercial 1.0.0 (`LICENSE`, resmî metin; SPDX kimliği `PolyForm-Noncommercial-1.0.0`). Cargo `license = "PolyForm-Noncommercial-1.0.0"`, `web/package.json` `"license": "SEE LICENSE IN LICENSE"`.
- **SPDX:** her `.rs/.ts/.tsx/.sql/.yml/.toml` kaynak dosyasının başında `SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0` + `SPDX-FileCopyrightText`. `scripts/check-spdx.sh` CI'da doğrular (eksik başlık = kırık build).
- **CLA:** `CLA.md` + `CONTRIBUTING.md`; PR'lar CLA'yı kabul ettiğini beyan eder (bot ileride). Lisans sahibine ileride lisansı değiştirme/yeniden lisanslama hakkı verir.
- **cargo-deny:** `deny.toml`: izinli lisanslar (MIT, Apache-2.0, BSD-2/3, ISC, Unicode-3.0, Zlib, MPL-2.0, CC0-1.0, 0BSD, OpenSSL-yok), **yasak: GPL/AGPL/LGPL-3 vb. güçlü copyleft**; advisories (yalnızca bilgi), bans (çift sürüm uyarı), sources (yalnızca crates.io). CI'da `cargo deny check`; yerelde kurulu değilse engel olarak `docs/progress/engeller.md`'ye yazılır.
- Bağımlılık lisans uyumu: PolyForm-NC kaynak-açık değil (OSI) → bağımlılıkların yalnızca **izinli** lisansla gelmesi yeterli; kopya-sol bulaşması engellenir.
- Üçüncü taraf notları `THIRD_PARTY_NOTICES` (`cargo about` ile üretilebilir; Faz 4 sonrası).

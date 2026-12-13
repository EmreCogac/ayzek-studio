# Katkı Rehberi
- Önce `docs/adr/` ve `docs/plan.md` okunur; mimari değişiklik = yeni/güncel ADR.
- CLA zorunludur ([CLA.md](CLA.md)).
- Her kaynak dosya SPDX başlığı taşır (`scripts/check-spdx.sh`).
- Kapı: `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `cargo deny check`, `cd web && npm run build`.
- **Gerçek sağlayıcıya istek atan otomatik test yazılmaz.** Testler `providers/mock` ve `wiremock` kullanır.
- Model/parametre/fiyat koda gömülmez; yalnızca `config/*.yml` override'ları.

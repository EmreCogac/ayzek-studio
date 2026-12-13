// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
use serde::{Deserialize, Serialize};
use sqlx::PgPool;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ModerationSettings {
    /// off | flag | block
    pub mode: String,
    /// open | closed (moderasyon sağlayıcısı erişilemezse)
    pub fail: String,
}

impl Default for ModerationSettings {
    fn default() -> Self {
        ModerationSettings {
            mode: "off".into(),
            fail: "open".into(),
        }
    }
}

/// Yapılandırılabilir rıza/aydınlatma metinleri (K-6). Varsayılanlar yer tutucudur — hukuki gözden geçirme gerekir.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ConsentTexts {
    pub version: String,
    pub aydinlatma_metni: String,
    pub acik_riza_metni: String,
}

impl Default for ConsentTexts {
    fn default() -> Self {
        ConsentTexts {
            version: "placeholder-1".into(),
            aydinlatma_metni: "[YER TUTUCU] Kişisel verilerin (yüz görüntüsü, ses) işlenmesine ilişkin aydınlatma metni buraya gelecek.".into(),
            acik_riza_metni: "[YER TUTUCU] Bu görsel/ses kaydının sahibi benim veya sahibinin açık yazılı iznine sahibim; yapay zekâ ile içerik üretiminde kullanılmasını kabul ediyorum.".into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(default)]
pub struct OrgSettings {
    /// Tahmin bu eşiğe eşit/üstündeyse job onay bekler (mikro-USD). `None` = kapalı.
    pub approval_threshold_usd_micro: Option<i64>,
    /// Aynalama sonrası sağlayıcıdaki medyayı sil.
    pub delete_provider_media: bool,
    pub moderation: ModerationSettings,
    pub consent: ConsentTexts,
    /// Sağlayıcı bakiyesi bunun altına inerse uyarı (mikro-USD).
    pub low_balance_usd_micro: Option<i64>,
}

pub async fn load_org_settings(pool: &PgPool) -> Result<OrgSettings, sqlx::Error> {
    let v: Option<serde_json::Value> =
        sqlx::query_scalar("SELECT settings FROM organization WHERE id = 1")
            .fetch_optional(pool)
            .await?;
    Ok(v.and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default())
}

pub async fn save_org_settings(pool: &PgPool, s: &OrgSettings) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE organization SET settings = $1, updated_at = now() WHERE id = 1")
        .bind(serde_json::to_value(s).expect("ayarlar serileşir"))
        .execute(pool)
        .await?;
    Ok(())
}

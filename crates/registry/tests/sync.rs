// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
use ayzek_core::test_db;
use ayzek_provider_mock::MockProvider;
use ayzek_registry::query::{self, AdminPatch, ModelFilter};
use ayzek_registry::{sync_provider, Overrides, SyncOptions};

#[tokio::test]
async fn sync_lists_all_models_and_versions_schemas() {
    let db = test_db!();
    let p = MockProvider::start("mock").await;
    let ov = Overrides::default();
    let r = sync_provider(&db.pool, &p, &ov, &SyncOptions::default())
        .await
        .unwrap();
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert_eq!(r.added, r.listed);
    // coming_soon hariç hepsi için şema sürümü 1
    assert_eq!(r.schema_versions_created, r.listed - 1);

    // ikinci senkron: hiçbir değişiklik/yeni sürüm yok
    let r2 = sync_provider(&db.pool, &p, &ov, &SyncOptions::default())
        .await
        .unwrap();
    assert_eq!(
        (r2.added, r2.changed, r2.schema_versions_created),
        (0, 0, 0)
    );
    // force: şemalar yeniden çekilir ama içerik aynı → yeni sürüm yok
    let r3 = sync_provider(
        &db.pool,
        &p,
        &ov,
        &SyncOptions {
            force: true,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert!(r3.schemas_fetched > 0);
    assert_eq!(r3.schema_versions_created, 0);

    let (rows, total) = query::list_models(
        &db.pool,
        &ModelFilter {
            include_coming_soon: true,
            ..Default::default()
        },
        100,
        0,
    )
    .await
    .unwrap();
    assert_eq!(total as usize, r.listed);
    assert_eq!(rows.len(), r.listed);
    let (visible, vt) = query::list_models(&db.pool, &ModelFilter::default(), 100, 0)
        .await
        .unwrap();
    assert_eq!(
        vt as usize,
        r.listed - 1,
        "coming_soon varsayılan olarak gizli"
    );
    assert!(visible.iter().all(|m| !m.coming_soon));

    // capability / kalite / arama / fiyat filtreleri
    let (i2v, _) = query::list_models(
        &db.pool,
        &ModelFilter {
            capability: Some("image_to_video".into()),
            ..Default::default()
        },
        100,
        0,
    )
    .await
    .unwrap();
    assert!(i2v.iter().any(|m| m.name == "mock-i2v"));
    let mi2v = i2v.iter().find(|m| m.name == "mock-i2v").unwrap();
    assert_eq!(mi2v.quality_tier, "balanced");
    assert_eq!(mi2v.capability_traits["last_frame"], true);
    let legacy = i2v.iter().find(|m| m.name == "mock-i2v-legacy").unwrap();
    assert_eq!(legacy.capability_traits.get("last_frame"), None);
    let (cheap, _) = query::list_models(
        &db.pool,
        &ModelFilter {
            max_cost_usd_micro: Some(5_000),
            ..Default::default()
        },
        100,
        0,
    )
    .await
    .unwrap();
    assert!(
        cheap
            .iter()
            .all(|m| m.list_cost_usd_micro.unwrap() <= 5_000)
            && !cheap.is_empty()
    );
    let (found, _) = query::list_models(
        &db.pool,
        &ModelFilter {
            q: Some("talking".into()),
            ..Default::default()
        },
        100,
        0,
    )
    .await
    .unwrap();
    assert_eq!(found.len(), 1);
    let (fast, _) = query::list_models(
        &db.pool,
        &ModelFilter {
            tier: Some("fast".into()),
            ..Default::default()
        },
        100,
        0,
    )
    .await
    .unwrap();
    assert_eq!(fast.len(), 1);

    // şema okunabilir
    let sch = query::current_schema(&db.pool, mi2v.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(sch.version, 1);
    assert_eq!(sch.form_schema["required"][0], "image_url");

    // facets
    let f = query::facets(&db.pool).await.unwrap();
    assert!(f
        .categories
        .iter()
        .any(|c| c.value == "Image to Video" && c.count >= 3));
    assert!(f.capabilities.iter().any(|c| c.value == "talking_avatar"));
}

#[tokio::test]
async fn admin_settings_survive_sync_and_hide_models() {
    let db = test_db!();
    let p = MockProvider::start("mock").await;
    let ov = Overrides::default();
    sync_provider(&db.pool, &p, &ov, &SyncOptions::default())
        .await
        .unwrap();
    let m = query::get_by_name(&db.pool, "mock", "mock-t2i")
        .await
        .unwrap()
        .unwrap();
    query::set_admin_settings(
        &db.pool,
        m.id,
        &AdminPatch {
            hidden: Some(true),
            display_name_override: Some("Resim Üretici".into()),
            category_override: Some("Görseller".into()),
            default_for_capabilities: Some(vec!["text_to_image".into()]),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    sync_provider(
        &db.pool,
        &p,
        &ov,
        &SyncOptions {
            force: true,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let m2 = query::get_by_name(&db.pool, "mock", "mock-t2i")
        .await
        .unwrap()
        .unwrap();
    assert!(m2.hidden);
    assert_eq!(
        (m2.display_name.as_str(), m2.category.as_str()),
        ("Resim Üretici", "Görseller")
    );
    let (vis, _) = query::list_models(&db.pool, &ModelFilter::default(), 100, 0)
        .await
        .unwrap();
    assert!(vis.iter().all(|x| x.name != "mock-t2i"));
    let (all, _) = query::list_models(
        &db.pool,
        &ModelFilter {
            include_hidden: true,
            ..Default::default()
        },
        100,
        0,
    )
    .await
    .unwrap();
    assert!(all.iter().any(|x| x.name == "mock-t2i"));
    // varsayılan model çözümleyici: gizli model dönmez
    assert!(query::default_model_for(&db.pool, "text_to_image")
        .await
        .unwrap()
        .is_none());
    let d = query::default_model_for(&db.pool, "image_to_video")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        d.name, "mock-i2v",
        "en yüksek katman (balanced) ve son kare yeteneği önde"
    );
    let c = query::candidates_for(&db.pool, "image_to_video", true, 10)
        .await
        .unwrap();
    assert!(c.iter().all(|x| x.capability_traits["last_frame"] == true));
}

#[tokio::test]
async fn overrides_change_capabilities_and_removed_models_are_kept() {
    let db = test_db!();
    let p = MockProvider::start("mock").await;
    let ov = Overrides::from_yaml_str("models:\n  - match: [\"mock-talking-avatar\"]\n    traits: { audio_seconds: [2.0, 60.0] }\n    quality_tier: best\n").unwrap();
    sync_provider(&db.pool, &p, &ov, &SyncOptions::default())
        .await
        .unwrap();
    let m = query::get_by_name(&db.pool, "mock", "mock-talking-avatar")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(m.quality_tier, "best");
    assert_eq!(m.capability_traits["audio_seconds"][1], 60.0);
    // sağlayıcı bir modeli kaldırırsa silinmez, işaretlenir: sahte kayıt ekleyip tekrar sync
    sqlx::query(
        "INSERT INTO provider_models (id, provider_id, name) VALUES ($1,'mock','ghost-model')",
    )
    .bind(ayzek_core::new_id())
    .execute(&db.pool)
    .await
    .unwrap();
    let r = sync_provider(&db.pool, &p, &ov, &SyncOptions::default())
        .await
        .unwrap();
    assert_eq!(r.removed, 1);
    let g = query::get_by_name(&db.pool, "mock", "ghost-model")
        .await
        .unwrap()
        .unwrap();
    assert!(g.removed_at.is_some());
}

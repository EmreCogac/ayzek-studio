// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
use ayzek_core::{test_db, Usd};
use ayzek_costs::budget::{self, NewBudget};
use ayzek_costs::report::{summary, GroupBy, ReportFilter};
use ayzek_costs::*;
use chrono::{Duration, Utc};
use uuid::Uuid;

async fn user(pool: &sqlx::PgPool) -> Uuid {
    let id = ayzek_core::new_id();
    sqlx::query("INSERT INTO users (id,email,password_hash,role) VALUES ($1,$2,'x','member')")
        .bind(id)
        .bind(format!("{id}@t.io"))
        .execute(pool)
        .await
        .unwrap();
    id
}

async fn job(pool: &sqlx::PgPool, u: Uuid, status: &str, est: i64, actual: Option<i64>) -> Uuid {
    let id = ayzek_core::new_id();
    sqlx::query(
        "INSERT INTO providers (id, display_name) VALUES ('mock','mock') ON CONFLICT DO NOTHING",
    )
    .execute(pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO jobs (id,user_id,provider_id,model_name,status,cost_estimate_usd_micro,cost_actual_usd_micro) VALUES ($1,$2,'mock','m1',$3,$4,$5)")
        .bind(id)
        .bind(u)
        .bind(status)
        .bind(est)
        .bind(actual)
        .execute(pool)
        .await
        .unwrap();
    id
}

async fn actual(pool: &sqlx::PgPool, u: Uuid, j: Uuid, usd: f64, model: &str) {
    insert_record(
        pool,
        &NewCost {
            job_id: Some(j),
            user_id: Some(u),
            provider_id: Some("mock".into()),
            model_name: Some(model.into()),
            capability: Some("image_to_video".into()),
            kind: CostKind::Actual,
            amount: Usd::from_f64(usd),
            source: "result_cost".into(),
            meta: serde_json::json!({}),
        },
    )
    .await
    .unwrap();
}

fn input(u: Uuid, est: f64) -> BudgetInput {
    BudgetInput {
        user_id: u,
        provider_id: "mock".into(),
        model_name: "m1".into(),
        estimate: Usd::from_f64(est),
        now: Utc::now(),
        approval_threshold: None,
    }
}

#[tokio::test]
async fn no_budgets_allows_everything() {
    let db = test_db!();
    let u = user(&db.pool).await;
    assert_eq!(
        evaluate(&db.pool, &input(u, 100.0)).await.unwrap(),
        BudgetDecision::Allow { warnings: vec![] }
    );
}

#[tokio::test]
async fn block_budget_counts_spent_and_pending() {
    let db = test_db!();
    let u = user(&db.pool).await;
    budget::create(
        &db.pool,
        &NewBudget {
            scope: BudgetScope::Global,
            scope_key: String::new(),
            period: BudgetPeriod::Daily,
            limit_usd_micro: 10_000_000,
            mode: BudgetMode::Block,
        },
    )
    .await
    .unwrap();
    let j = job(&db.pool, u, "completed", 3_000_000, Some(3_000_000)).await;
    actual(&db.pool, u, j, 3.0, "m1").await;
    // 3 harcandı + 4 bekleyen + 2 yeni = 9 → izinli (%80 uyarısı)
    job(&db.pool, u, "running", 4_000_000, None).await;
    match evaluate(&db.pool, &input(u, 2.0)).await.unwrap() {
        BudgetDecision::Allow { warnings } => assert_eq!(warnings.len(), 1, "{warnings:?}"),
        d => panic!("{d:?}"),
    }
    // 3 + 4 + 4 = 11 > 10 → engel
    assert!(matches!(
        evaluate(&db.pool, &input(u, 4.0)).await.unwrap(),
        BudgetDecision::Block { .. }
    ));
}

#[tokio::test]
async fn user_scoped_budget_ignores_other_users_and_approve_mode_needs_approval() {
    let db = test_db!();
    let (a, b) = (user(&db.pool).await, user(&db.pool).await);
    budget::create(
        &db.pool,
        &NewBudget {
            scope: BudgetScope::User,
            scope_key: a.to_string(),
            period: BudgetPeriod::Monthly,
            limit_usd_micro: 1_000_000,
            mode: BudgetMode::Approve,
        },
    )
    .await
    .unwrap();
    assert!(matches!(
        evaluate(&db.pool, &input(a, 2.0)).await.unwrap(),
        BudgetDecision::NeedsApproval { .. }
    ));
    assert!(
        matches!(
            evaluate(&db.pool, &input(b, 2.0)).await.unwrap(),
            BudgetDecision::Allow { .. }
        ),
        "başka kullanıcının bütçesi etkilemez"
    );
}

#[tokio::test]
async fn approval_threshold_and_inactive_budget() {
    let db = test_db!();
    let u = user(&db.pool).await;
    let mut i = input(u, 5.0);
    i.approval_threshold = Some(5_000_000);
    assert!(
        matches!(
            evaluate(&db.pool, &i).await.unwrap(),
            BudgetDecision::NeedsApproval { .. }
        ),
        "eşiğe eşit → onay"
    );
    i.estimate = Usd::from_f64(4.99);
    assert!(matches!(
        evaluate(&db.pool, &i).await.unwrap(),
        BudgetDecision::Allow { .. }
    ));
    let b = budget::create(
        &db.pool,
        &NewBudget {
            scope: BudgetScope::Provider,
            scope_key: "mock".into(),
            period: BudgetPeriod::Daily,
            limit_usd_micro: 1,
            mode: BudgetMode::Block,
        },
    )
    .await
    .unwrap();
    assert!(matches!(
        evaluate(&db.pool, &i).await.unwrap(),
        BudgetDecision::Block { .. }
    ));
    budget::set_active(&db.pool, b.id, false).await.unwrap();
    assert!(matches!(
        evaluate(&db.pool, &i).await.unwrap(),
        BudgetDecision::Allow { .. }
    ));
}

#[tokio::test]
async fn warn_mode_only_warns_and_rejected_pending_not_counted() {
    let db = test_db!();
    let u = user(&db.pool).await;
    budget::create(
        &db.pool,
        &NewBudget {
            scope: BudgetScope::Model,
            scope_key: "m1".into(),
            period: BudgetPeriod::Daily,
            limit_usd_micro: 1_000_000,
            mode: BudgetMode::Warn,
        },
    )
    .await
    .unwrap();
    let rej = job(&db.pool, u, "awaiting_approval", 50_000_000, None).await;
    sqlx::query("UPDATE jobs SET approval_state='rejected' WHERE id=$1")
        .bind(rej)
        .execute(&db.pool)
        .await
        .unwrap();
    match evaluate(&db.pool, &input(u, 2.0)).await.unwrap() {
        BudgetDecision::Allow { warnings } => assert_eq!(warnings.len(), 1),
        d => panic!("{d:?}"),
    }
}

#[tokio::test]
async fn cost_records_are_append_only() {
    let db = test_db!();
    let u = user(&db.pool).await;
    let j = job(&db.pool, u, "completed", 1, Some(1)).await;
    actual(&db.pool, u, j, 1.0, "m1").await;
    assert!(sqlx::query("UPDATE cost_records SET amount_usd_micro = 0")
        .execute(&db.pool)
        .await
        .is_err());
    assert!(sqlx::query("DELETE FROM cost_records")
        .execute(&db.pool)
        .await
        .is_err());
}

#[tokio::test]
async fn reports_group_and_total_match() {
    let db = test_db!();
    let u = user(&db.pool).await;
    let j1 = job(&db.pool, u, "completed", 1, Some(1)).await;
    let j2 = job(&db.pool, u, "completed", 1, Some(1)).await;
    actual(&db.pool, u, j1, 1.5, "m1").await;
    actual(&db.pool, u, j2, 0.5, "m2").await;
    insert_record(
        &db.pool,
        &NewCost {
            job_id: Some(j1),
            user_id: Some(u),
            provider_id: Some("mock".into()),
            model_name: Some("m1".into()),
            capability: None,
            kind: CostKind::Adjustment,
            amount: Usd::from_f64(-0.25),
            source: "refund".into(),
            meta: serde_json::json!({}),
        },
    )
    .await
    .unwrap();
    let (from, to) = (
        Utc::now() - Duration::hours(1),
        Utc::now() + Duration::hours(1),
    );
    let by_model = summary(&db.pool, from, to, GroupBy::Model, &ReportFilter::default())
        .await
        .unwrap();
    assert_eq!(
        by_model
            .iter()
            .map(|r| (r.key.as_str(), r.actual_usd_micro))
            .collect::<Vec<_>>(),
        vec![("m1", 1_250_000), ("m2", 500_000)]
    );
    let total: i64 = by_model.iter().map(|r| r.actual_usd_micro).sum();
    let by_day = summary(&db.pool, from, to, GroupBy::Day, &ReportFilter::default())
        .await
        .unwrap();
    assert_eq!(
        by_day.iter().map(|r| r.actual_usd_micro).sum::<i64>(),
        total,
        "gruplamalar aynı toplamı vermeli"
    );
    let by_user = summary(
        &db.pool,
        from,
        to,
        GroupBy::User,
        &ReportFilter {
            model_name: Some("m2".into()),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(by_user[0].actual_usd_micro, 500_000);
    let total_job = record::job_actual_total(&db.pool, j1).await.unwrap();
    assert_eq!(total_job, Usd(1_250_000));
}

#[tokio::test]
async fn org_settings_roundtrip_with_placeholder_consent() {
    let db = test_db!();
    sqlx::query("INSERT INTO organization (id, name) VALUES (1, 'Test')")
        .execute(&db.pool)
        .await
        .unwrap();
    let mut s = load_org_settings(&db.pool).await.unwrap();
    assert!(s.consent.aydinlatma_metni.contains("YER TUTUCU"));
    s.approval_threshold_usd_micro = Some(2_000_000);
    s.delete_provider_media = true;
    save_org_settings(&db.pool, &s).await.unwrap();
    assert_eq!(load_org_settings(&db.pool).await.unwrap(), s);
}

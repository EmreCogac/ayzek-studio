// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
//! Olay dağıtıcı (ADR-0013): Postgres `LISTEN job_events` → bellek içi broadcast. NOTIFY garantisiz olduğundan
//! istemciler her bildirimde DB'den `id > last` ile okur (tablo gerçek kaynak).
use sqlx::PgPool;
use std::sync::Mutex;
use std::time::Instant;
use tokio::sync::broadcast;
use uuid::Uuid;

#[derive(Clone)]
pub struct EventHub {
    pub tx: broadcast::Sender<i64>,
}

impl EventHub {
    pub fn start(pool: PgPool) -> EventHub {
        let (tx, _) = broadcast::channel(1024);
        let tx2 = tx.clone();
        tokio::spawn(async move {
            loop {
                match sqlx::postgres::PgListener::connect_with(&pool).await {
                    Ok(mut l) => {
                        if l.listen("job_events").await.is_err() {
                            tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                            continue;
                        }
                        while let Ok(n) = l.recv().await {
                            let id = serde_json::from_str::<serde_json::Value>(n.payload())
                                .ok()
                                .and_then(|v| v.get("event_id").and_then(|i| i.as_i64()))
                                .unwrap_or(0);
                            let _ = tx2.send(id);
                        }
                    }
                    Err(e) => tracing::warn!(error = %e, "LISTEN bağlantısı kurulamadı"),
                }
                tokio::time::sleep(std::time::Duration::from_secs(2)).await;
            }
        });
        EventHub { tx }
    }
}

/// SSE için tek kullanımlık, kısa ömürlü biletler (EventSource header gönderemez).
#[derive(Default)]
pub struct TicketStore {
    m: Mutex<std::collections::HashMap<String, (Uuid, Instant)>>,
}

impl TicketStore {
    pub fn issue(&self, user: Uuid) -> String {
        let t = ayzek_core::crypto::random_token(24);
        let mut m = self.m.lock().unwrap();
        m.retain(|_, (_, at)| at.elapsed().as_secs() < 60);
        m.insert(t.clone(), (user, Instant::now()));
        t
    }
    /// Bileti tüketir (tek kullanım).
    pub fn redeem(&self, t: &str) -> Option<Uuid> {
        let (u, at) = self.m.lock().unwrap().remove(t)?;
        (at.elapsed().as_secs() < 60).then_some(u)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ticket_is_single_use() {
        let s = TicketStore::default();
        let u = Uuid::now_v7();
        let t = s.issue(u);
        assert_eq!(s.redeem(&t), Some(u));
        assert_eq!(s.redeem(&t), None);
        assert_eq!(s.redeem("uydurma"), None);
    }
}

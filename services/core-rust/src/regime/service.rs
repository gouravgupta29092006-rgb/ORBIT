use super::{domain::Thresholds, repository};
use sqlx::SqlitePool;
use tokio::{
    sync::watch,
    task::JoinHandle,
    time::{sleep, Duration},
};
pub fn start(pool: SqlitePool, t: Thresholds, mut stop: watch::Receiver<bool>) -> JoinHandle<()> {
    tokio::spawn(async move {
        loop {
            if *stop.borrow() {
                break;
            }
            if let Ok(groups) = repository::groups(&pool).await {
                for (pair, tf) in groups {
                    if *stop.borrow() {
                        return;
                    }
                    if let Err(e) = repository::rebuild(&pool, &pair, &tf, &t).await {
                        tracing::warn!(pair,tf, error=%e,"regime calculation failed");
                        let _=sqlx::query("INSERT INTO regime_runs VALUES(?,?,'', 'calculation_failed', ?) ON CONFLICT(pair_id,interval) DO UPDATE SET error='calculation_failed'")
                          .bind(&pair).bind(&tf).bind(crate::market::domain::now_ms()).execute(&pool).await;
                    }
                }
            }
            tokio::select! { _=stop.changed()=>break, _=sleep(Duration::from_secs(20))=>{} }
        }
    })
}

use super::{calculator, repository, Parameters};
use crate::market::domain::now_ms;
use sqlx::SqlitePool;
use std::time::Duration;
use tokio::{sync::watch, task::JoinHandle, time::sleep};

pub async fn start(
    pool: SqlitePool,
    parameters: Parameters,
    mut stop: watch::Receiver<bool>,
) -> Result<JoinHandle<()>, String> {
    let id = repository::initialize(&pool, &parameters).await?;
    Ok(tokio::spawn(async move {
        loop {
            if *stop.borrow() {
                break;
            }
            let result = tokio::select! {
                _ = stop.changed() => break,
                result = process_one(&pool, &id, &parameters) => result,
            };
            let delay = match result {
                Ok(true) => {
                    let _ = sqlx::query("UPDATE quant_active SET last_run_ms=?,last_error=NULL,processed_blocks=processed_blocks+1 WHERE singleton=1")
                        .bind(now_ms()).execute(&pool).await;
                    0
                }
                Ok(false) => 5,
                Err(error) => {
                    tracing::error!(code=%error, "quant calculation failed");
                    let _ = sqlx::query("UPDATE quant_active SET last_run_ms=?,last_error='calculation_failed' WHERE singleton=1")
                        .bind(now_ms()).execute(&pool).await;
                    15
                }
            };
            tokio::select! { _ = stop.changed() => break, _ = sleep(Duration::from_secs(delay)) => {} }
        }
    }))
}
async fn process_one(pool: &SqlitePool, id: &str, parameters: &Parameters) -> Result<bool, String> {
    let Some(job) = repository::next_job(pool).await? else {
        return Ok(false);
    };
    let result = async {
        let (candles, future) = repository::inputs(pool, &job).await?;
        let p = parameters.clone();
        let features = tokio::task::spawn_blocking(move || calculator::calculate(&candles, &p))
            .await
            .map_err(|_| "calculation_task_failed")??;
        repository::commit(pool, &job, id, &features, future).await
    }
    .await;
    if let Err(error) = result {
        repository::defer(pool, &job).await?;
        return Err(error);
    }
    Ok(true)
}

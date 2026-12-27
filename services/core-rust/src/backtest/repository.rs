use super::domain::*;
use crate::{quant::Parameters, regime::domain::Thresholds};
use serde_json::{json, Value};
use sqlx::SqlitePool;
pub async fn recover(pool: &SqlitePool) -> Result<(), String> {
    sqlx::query("UPDATE backtest_experiments SET status='failed',updated_ms=?,summary=json_set(summary,'$.reasons',json('[\"interrupted_by_restart\"]')) WHERE status IN ('created','running')")
        .bind(crate::market::domain::now_ms()).execute(pool).await.map_err(|e|e.to_string())?;
    Ok(())
}
pub async fn create(
    pool: &SqlitePool,
    c: &ExperimentConfig,
    s: &Strategy,
    series: &[Series],
    p: &Parameters,
    t: &Thresholds,
) -> Result<(String, bool), String> {
    let snapshot =
        json!({"version":VERSION,"config":c,"strategy":s,"quant":p,"thresholds":t,"series":series});
    let digest = super::data::fingerprint(&snapshot)?;
    let id = format!("bt-{digest}");
    let raw = serde_json::to_string(&snapshot).map_err(|e| e.to_string())?;
    let now = crate::market::domain::now_ms();
    let mut tx = pool.begin().await.map_err(|e| e.to_string())?;
    let old: Option<String> =
        sqlx::query_scalar("SELECT snapshot FROM backtest_experiments WHERE id=?")
            .bind(&id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|e| e.to_string())?;
    if let Some(old) = old {
        if old != raw {
            return Err("experiment hash collision".into());
        }
        return Ok((id, false));
    }
    let strategy_id = format!("{}-{}", s.name, super::data::fingerprint(s)?);
    let strategy_raw = serde_json::to_string(s).map_err(|e| e.to_string())?;
    sqlx::query("INSERT OR IGNORE INTO backtest_strategies(id,payload) VALUES(?,?)")
        .bind(strategy_id)
        .bind(strategy_raw)
        .execute(&mut *tx)
        .await
        .map_err(|e| e.to_string())?;
    sqlx::query("INSERT INTO backtest_experiments(id,status,created_ms,updated_ms,snapshot,summary) VALUES(?,'created',?,?,?,?)")
        .bind(&id).bind(now).bind(now).bind(raw).bind(json!({"coverage":series.iter().map(|s|&s.coverage).collect::<Vec<_>>()}).to_string())
        .execute(&mut *tx).await.map_err(|e|e.to_string())?;
    tx.commit().await.map_err(|e| e.to_string())?;
    Ok((id, true))
}
pub async fn running(pool: &SqlitePool, id: &str) -> Result<(), String> {
    sqlx::query("UPDATE backtest_experiments SET status='running',updated_ms=? WHERE id=?")
        .bind(crate::market::domain::now_ms())
        .bind(id)
        .execute(pool)
        .await
        .map_err(|e| e.to_string())?;
    Ok(())
}
pub async fn fail(pool: &SqlitePool, id: &str, reason: &str) -> Result<(), String> {
    sqlx::query("UPDATE backtest_experiments SET status='failed',updated_ms=?,summary=json_set(summary,'$.reasons',json(?)) WHERE id=?")
        .bind(crate::market::domain::now_ms()).bind(json!([reason]).to_string()).bind(id)
        .execute(pool).await.map_err(|e|e.to_string())?;
    Ok(())
}
pub async fn save(pool: &SqlitePool, id: &str, r: ResultSet) -> Result<(), String> {
    let mut tx = pool.begin().await.map_err(|e| e.to_string())?;
    for (kind, rows) in [
        ("trades", serde_json::to_value(&r.run.trades)),
        ("orders", serde_json::to_value(&r.run.orders)),
        ("equity", serde_json::to_value(&r.run.equity)),
        ("windows", serde_json::to_value(&r.windows)),
    ] {
        let rows = rows.map_err(|e| e.to_string())?;
        for (i, row) in rows
            .as_array()
            .ok_or("invalid result rows")?
            .iter()
            .enumerate()
        {
            sqlx::query(
                "INSERT INTO backtest_items(experiment_id,kind,sequence,payload) VALUES(?,?,?,?)",
            )
            .bind(id)
            .bind(kind)
            .bind(i as i64)
            .bind(row.to_string())
            .execute(&mut *tx)
            .await
            .map_err(|e| e.to_string())?;
        }
    }
    let summary = json!({"validation_status":r.status,"statistical_validation_passed":r.statistical_validation_passed,"reasons":r.reasons,"coverage":r.coverage,
        "metrics":r.run.metrics,"stress":r.stress,"sensitivity":r.sensitivity,"breakdown":r.breakdown});
    sqlx::query(
        "UPDATE backtest_experiments SET status='completed',updated_ms=?,summary=? WHERE id=?",
    )
    .bind(crate::market::domain::now_ms())
    .bind(summary.to_string())
    .bind(id)
    .execute(&mut *tx)
    .await
    .map_err(|e| e.to_string())?;
    tx.commit().await.map_err(|e| e.to_string())
}
pub async fn detail(pool: &SqlitePool, id: &str) -> Result<Option<Value>, String> {
    let row: Option<(String, i64, i64, String, String)> = sqlx::query_as(
        "SELECT status,created_ms,updated_ms,json_object('config',json_extract(snapshot,'$.config'),'strategy',json_extract(snapshot,'$.strategy'),'version',json_extract(snapshot,'$.version')),summary FROM backtest_experiments WHERE id=?",
    )
    .bind(id)
    .fetch_optional(pool)
    .await
    .map_err(|e| e.to_string())?;
    row.map(|(status,created,updated,snapshot,summary)|{
        let snap:Value=serde_json::from_str(&snapshot).map_err(|e|e.to_string())?;
        let summary:Value=serde_json::from_str(&summary).map_err(|e|e.to_string())?;
        Ok(json!({"id":id,"status":status,"created_ms":created,"updated_ms":updated,
            "config":snap["config"],"strategy":snap["strategy"],"version":snap["version"],"summary":summary}))
    }).transpose()
}

use super::{domain::Config, scanner};
use crate::market::domain::now_ms;
use sqlx::SqlitePool;
use tokio::{
    sync::watch,
    task::JoinHandle,
    time::{sleep, Duration},
};
pub fn start(pool: SqlitePool, c: Config, mut stop: watch::Receiver<bool>) -> JoinHandle<()> {
    tokio::spawn(async move {
        loop {
            if *stop.borrow() {
                break;
            }
            if let Err(e) = scanner::scan(&pool, &c, now_ms()).await {
                tracing::warn!(error=%e,"opportunity scan failed");
            }
            tokio::select! {_=stop.changed()=>break,_=sleep(Duration::from_secs(c.interval_seconds))=>{}}
        }
    })
}

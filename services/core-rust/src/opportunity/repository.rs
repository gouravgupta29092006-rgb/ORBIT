use super::{detectors, domain::*, feasibility, lifecycle, scoring};
use crate::market::domain::MarketPair;
use sqlx::SqlitePool;

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}
fn id(
    pair: &str,
    category: Category,
    direction: Direction,
    tf: &str,
    close: i64,
    config: &str,
) -> String {
    let key = format!(
        "{pair}|{}|{}|{tf}|{close}|{config}",
        category.name(),
        direction.name()
    );
    let h = key.bytes().fold(0xcbf29ce484222325u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x100000001b3)
    });
    format!("opp-{h:016x}")
}
fn fingerprint(o: &Opportunity) -> Result<String, String> {
    let mut copy = o.clone();
    copy.updated_ms = 0;
    copy.status.clear();
    serde_json::to_string(&copy).map_err(err)
}
async fn event(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    id: &str,
    at: i64,
    from: Option<&str>,
    to: &str,
    reason: &str,
) -> Result<(), String> {
    sqlx::query("INSERT INTO opportunity_events(opportunity_id,at_ms,from_status,to_status,reason) VALUES(?,?,?,?,?)")
        .bind(id).bind(at).bind(from).bind(to).bind(reason).execute(&mut **tx).await.map_err(err)?;
    Ok(())
}
async fn snapshot(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    o: &Opportunity,
    rank: Option<i64>,
    at: i64,
) -> Result<(), String> {
    sqlx::query("INSERT INTO opportunity_snapshots(opportunity_id,at_ms,score,rank,payload) VALUES(?,?,?,?,?)")
        .bind(&o.id).bind(at).bind(i64::from(o.score.preliminary)).bind(rank)
        .bind(serde_json::to_string(o).map_err(err)?).execute(&mut **tx).await.map_err(err)?;
    Ok(())
}
async fn retire(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    mut o: Opportunity,
    status: &str,
    reason: &str,
    now: i64,
) -> Result<(), String> {
    let from = o.status.clone();
    o.status = status.into();
    o.updated_ms = now;
    o.reasons.push(reason.into());
    sqlx::query("UPDATE opportunities SET status=?,rank=NULL,updated_ms=?,payload=? WHERE id=?")
        .bind(status)
        .bind(now)
        .bind(serde_json::to_string(&o).map_err(err)?)
        .bind(&o.id)
        .execute(&mut **tx)
        .await
        .map_err(err)?;
    event(tx, &o.id, now, Some(&from), status, reason).await?;
    snapshot(tx, &o, None, now).await
}
pub async fn evaluate_pair(
    pool: &SqlitePool,
    pair: &MarketPair,
    contexts: &[Context],
    config: &Config,
    now: i64,
) -> Result<(), String> {
    let mut tx = pool.begin().await.map_err(err)?;
    let existing: Vec<String> = sqlx::query_scalar(
        "SELECT payload FROM opportunities WHERE pair_id=? AND status IN ('qualifying','ranked')",
    )
    .bind(&pair.id)
    .fetch_all(&mut *tx)
    .await
    .map_err(err)?;
    let mut active: Vec<Opportunity> = existing
        .iter()
        .map(|s| serde_json::from_str(s).map_err(err))
        .collect::<Result<_, _>>()?;
    let mut detected = Vec::new();
    for c in contexts {
        let signals = detectors::detect(c);
        for s in signals {
            if s.compatible {
                detected.push((s.category, s.direction, c.current.timeframe.clone()));
            }
            let key = active.iter().position(|o| {
                o.category == s.category
                    && o.direction == s.direction
                    && o.timeframe == c.current.timeframe
            });
            let mut old = key.map(|i| active.remove(i));
            let f = feasibility::evaluate(c, config);
            let score = scoring::score(c, &s, &f, config);
            let mut reasons = lifecycle::qualify(&s, &f, &score, config);
            if !c.healthy {
                reasons.push("provider_unhealthy".into());
            }
            if c.current
                .dimensions
                .get("volatility")
                .is_some_and(|v| v.label == "extreme_volatility")
            {
                reasons.push("extreme_volatility".into());
            }
            if old.is_none() && reasons.is_empty() {
                let count: i64 = sqlx::query_scalar(
                    "SELECT count(*) FROM opportunities WHERE status IN ('qualifying','ranked')",
                )
                .fetch_one(&mut *tx)
                .await
                .map_err(err)?;
                if count >= i64::try_from(config.max_active).map_err(err)? {
                    reasons.push("active_capacity_reached".into());
                }
            }
            let qualifies = reasons.is_empty();
            if let Some(ref o) = old {
                let adverse = match s.direction {
                    Direction::Bullish => o.discovery_price.checked_sub(c.price),
                    Direction::Bearish => c.price.checked_sub(o.discovery_price),
                    Direction::Observational => None,
                }
                .and_then(|v| v.checked_div(o.discovery_price))
                .is_some_and(|v| v >= rust_decimal::Decimal::new(2, 2));
                if adverse {
                    retire(
                        &mut tx,
                        o.clone(),
                        "invalidated",
                        "reference_price_adverse_move",
                        now,
                    )
                    .await?;
                    continue;
                }
                if !qualifies {
                    retire(&mut tx, o.clone(), "invalidated", &reasons.join(","), now).await?;
                    continue;
                }
            }
            let oid = old.as_ref().map_or_else(
                || {
                    id(
                        &pair.id,
                        s.category,
                        s.direction,
                        &c.current.timeframe,
                        c.current.close_ms,
                        &config.id(),
                    )
                },
                |o| o.id.clone(),
            );
            let existing_id: bool =
                sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM opportunities WHERE id=?)")
                    .bind(&oid)
                    .fetch_one(&mut *tx)
                    .await
                    .map_err(err)?;
            let mut reopened = false;
            if old.is_none() && existing_id {
                let raw: String =
                    sqlx::query_scalar("SELECT payload FROM opportunities WHERE id=?")
                        .bind(&oid)
                        .fetch_one(&mut *tx)
                        .await
                        .map_err(err)?;
                let mut prior: Opportunity = serde_json::from_str(&raw).map_err(err)?;
                if prior.status != "rejected" || !qualifies {
                    continue;
                }
                event(
                    &mut tx,
                    &oid,
                    now,
                    Some("rejected"),
                    "evaluating",
                    "new_evidence",
                )
                .await?;
                event(
                    &mut tx,
                    &oid,
                    now,
                    Some("evaluating"),
                    "qualifying",
                    "eligibility_restored",
                )
                .await?;
                prior.status = "qualifying".into();
                old = Some(prior);
                reopened = true;
            }
            let mut o = Opportunity {
                id: oid,
                asset: pair.base_id.clone(),
                pair: pair.id.clone(),
                provider: pair.provider.clone(),
                market_type: pair.market_type.clone(),
                provenance: if pair.provider == "solana" {
                    "unverified_third_party"
                } else {
                    "exchange_rest_snapshot"
                }
                .into(),
                category: s.category,
                direction: s.direction,
                stage: s.stage,
                timeframe: c.current.timeframe.clone(),
                higher_timeframes: c.higher.iter().map(|o| o.timeframe.clone()).collect(),
                higher_sources: c
                    .higher
                    .iter()
                    .map(|o| (o.timeframe.clone(), (o.close_ms, o.available_ms)))
                    .collect(),
                source_definition: c.current.definition_id.clone(),
                discovered_ms: old.as_ref().map_or(now, |o| o.discovered_ms),
                updated_ms: now,
                source_ms: c.current.close_ms,
                available_ms: c.current.available_ms,
                reference_price: c.price,
                discovery_price: old.as_ref().map_or(c.price, |o| o.discovery_price),
                indicators: s.evidence,
                regime: c.current.dimensions.clone(),
                compatible: s.compatible,
                feasibility: f,
                volatility: c.current.indicators.get("ewma_volatility").copied(),
                downside_proxy: c
                    .current
                    .indicators
                    .iter()
                    .find(|(k, _)| k.starts_with("atr_"))
                    .and_then(|(_, v)| v.checked_div(c.price)),
                score,
                scoring_version: config.id(),
                expected_value: None,
                status: old.as_ref().map_or_else(String::new, |o| o.status.clone()),
                reasons,
            };
            if let Some(old) = old {
                if reopened || fingerprint(&old)? != fingerprint(&o)? {
                    sqlx::query("UPDATE opportunities SET score=?,updated_ms=?,payload=?,fingerprint=?,status=? WHERE id=?")
                        .bind(i64::from(o.score.preliminary)).bind(now).bind(serde_json::to_string(&o).map_err(err)?)
                        .bind(fingerprint(&o)?).bind(&o.status).bind(&o.id).execute(&mut *tx).await.map_err(err)?;
                    let rank: Option<i64> =
                        sqlx::query_scalar("SELECT rank FROM opportunities WHERE id=?")
                            .bind(&o.id)
                            .fetch_one(&mut *tx)
                            .await
                            .map_err(err)?;
                    snapshot(&mut tx, &o, rank, now).await?;
                }
            } else {
                let (next, events) = lifecycle::initial(o, qualifies);
                o = next;
                // Exchange symbols are grouped conservatively across CEX providers. DEX addresses stay distinct.
                let symbol = pair.base_id.split(':').nth(1).unwrap_or(&pair.base_id);
                let exposure = if pair.provider == "solana" {
                    pair.base_id.clone()
                } else {
                    format!("cex:{symbol}")
                };
                sqlx::query("INSERT INTO opportunities(id,asset,exposure,pair_id,provider,category,direction,timeframe,status,score,discovered_ms,updated_ms,payload,fingerprint) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?)")
                    .bind(&o.id).bind(&o.asset).bind(exposure).bind(&o.pair).bind(&o.provider).bind(o.category.name())
                    .bind(o.direction.name()).bind(&o.timeframe).bind(&o.status).bind(i64::from(o.score.preliminary))
                    .bind(now).bind(now).bind(serde_json::to_string(&o).map_err(err)?).bind(fingerprint(&o)?)
                    .execute(&mut *tx).await.map_err(err)?;
                for (from, to, reason) in events {
                    event(&mut tx, &o.id, now, from.as_deref(), &to, &reason).await?;
                }
                snapshot(&mut tx, &o, None, now).await?;
            }
        }
    }
    for o in active {
        let stale = o
            .timeframe
            .parse::<crate::market::domain::Interval>()
            .map_or(true, |tf| now - o.source_ms > 3 * tf.ms());
        let superseded = detected.iter().any(|(category, direction, tf)| {
            *category == o.category && *direction != o.direction && *tf == o.timeframe
        });
        retire(
            &mut tx,
            o,
            if stale {
                "expired"
            } else if superseded {
                "superseded"
            } else {
                "invalidated"
            },
            if superseded {
                "new_direction"
            } else {
                "signal_unavailable_or_changed"
            },
            now,
        )
        .await?;
    }
    tx.commit().await.map_err(err)
}
pub async fn rank(pool: &SqlitePool, now: i64) -> Result<(), String> {
    let definition =
        crate::regime::repository::definition_id(pool, &crate::regime::domain::Thresholds::load()?)
            .await?;
    let mut tx = pool.begin().await.map_err(err)?;
    let dirty: Vec<(String, String)> =
        sqlx::query_as("SELECT DISTINCT pair_id,interval FROM quant_dirty")
            .fetch_all(&mut *tx)
            .await
            .map_err(err)?;
    let dirty: std::collections::HashSet<_> = dirty.into_iter().collect();
    let health: Vec<(String, String)> =
        sqlx::query_as("SELECT provider,payload FROM provider_health")
            .fetch_all(&mut *tx)
            .await
            .map_err(err)?;
    let healthy: std::collections::HashSet<_> = health
        .iter()
        .filter(|(_, v)| super::scanner::healthy(v, now))
        .map(|(p, _)| p.as_str())
        .collect();
    let rows:Vec<(String,String,String)>=sqlx::query_as("SELECT id,exposure || '|' || category || '|' || direction || '|' || timeframe,payload FROM opportunities WHERE status IN ('qualifying','ranked') ORDER BY score DESC,id ASC")
      .fetch_all(&mut *tx).await.map_err(err)?;
    let mut seen = std::collections::HashSet::new();
    let mut rank = 0i64;
    for (id, key, raw) in rows {
        let mut o: Opportunity = serde_json::from_str(&raw).map_err(err)?;
        if o.source_definition != definition
            || dirty.contains(&(o.pair.clone(), o.timeframe.clone()))
        {
            retire(
                &mut tx,
                o,
                "invalidated",
                "source_definition_changed_or_dirty",
                now,
            )
            .await?;
            continue;
        }
        if !healthy.contains(o.provider.as_str()) {
            retire(&mut tx, o, "invalidated", "provider_unhealthy", now).await?;
            continue;
        }
        let stale = o
            .timeframe
            .parse::<crate::market::domain::Interval>()
            .map_or(true, |tf| now - o.source_ms > 3 * tf.ms());
        if stale {
            retire(&mut tx, o, "expired", "stale_source", now).await?;
            continue;
        }
        let winner = seen.insert(key);
        let new_rank = if winner {
            rank += 1;
            Some(rank)
        } else {
            None
        };
        let status = if winner { "ranked" } else { "qualifying" };
        let old_rank: Option<i64> = sqlx::query_scalar("SELECT rank FROM opportunities WHERE id=?")
            .bind(&id)
            .fetch_one(&mut *tx)
            .await
            .map_err(err)?;
        if o.status != status || old_rank != new_rank {
            let from = o.status.clone();
            o.status = status.into();
            o.updated_ms = now;
            sqlx::query(
                "UPDATE opportunities SET status=?,rank=?,updated_ms=?,payload=? WHERE id=?",
            )
            .bind(status)
            .bind(new_rank)
            .bind(now)
            .bind(serde_json::to_string(&o).map_err(err)?)
            .bind(&id)
            .execute(&mut *tx)
            .await
            .map_err(err)?;
            if from != status {
                event(
                    &mut tx,
                    &id,
                    now,
                    Some(&from),
                    status,
                    if winner {
                        "ranked"
                    } else {
                        "duplicate_exposure"
                    },
                )
                .await?;
            }
            snapshot(&mut tx, &o, new_rank, now).await?;
        }
    }
    tx.commit().await.map_err(err)
}
pub async fn invalidate_all(pool: &SqlitePool, now: i64) -> Result<(), String> {
    let mut tx = pool.begin().await.map_err(err)?;
    let rows: Vec<String> = sqlx::query_scalar(
        "SELECT payload FROM opportunities WHERE status IN ('qualifying','ranked')",
    )
    .fetch_all(&mut *tx)
    .await
    .map_err(err)?;
    for raw in rows {
        let o: Opportunity = serde_json::from_str(&raw).map_err(err)?;
        retire(&mut tx, o, "invalidated", "configuration_changed", now).await?;
    }
    tx.commit().await.map_err(err)
}
pub async fn store_config(pool: &SqlitePool, c: &Config) -> Result<(), String> {
    sqlx::query("INSERT OR IGNORE INTO opportunity_configs VALUES(?,?)")
        .bind(c.id())
        .bind(serde_json::to_string(c).map_err(err)?)
        .execute(pool)
        .await
        .map_err(err)?;
    Ok(())
}

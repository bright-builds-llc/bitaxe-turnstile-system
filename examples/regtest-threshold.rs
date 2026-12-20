//! Offline operator fixture for a disposable staging network. No HTTP listener.
use bwg_core::stratum_v1::PostgresAcceptedWorkOutbox;
use sqlx::PgPool;
use std::{
    env,
    time::{SystemTime, UNIX_EPOCH},
};
#[path = "production-path-rehearsal/synthetic.rs"]
mod synthetic;

fn now_unix_seconds() -> Option<u64> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .map(|duration| duration.as_secs())
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    if env::var("BWG_SPLIT_NETWORK")? != "regtest"
        || std::fs::read_to_string("/run/bwg-chain")?.trim() != "regtest"
    {
        return Err("requires isolated regtest".into());
    }
    let challenge = env::args().nth(1).ok_or("challenge required")?;
    let database = env::var("BWG_POOL_ADAPTER_DATABASE_URL")?;
    if !database.ends_with("/regtest_adapter") {
        return Err("test database required".into());
    }
    let pool = PgPool::connect(&database).await?;
    let outbox = PostgresAcceptedWorkOutbox::connect(&database).await?;
    let report = synthetic::delivery_evidence(&pool, &challenge).await?;
    if report["realAcknowledged"].as_u64().unwrap_or_default() == 0
        || report["syntheticAcknowledged"] != 0
        || !synthetic::queue(&pool, &outbox, &challenge).await?
    {
        return Err("expected acknowledged CPU work for an unfinished rehearsal".into());
    }
    println!("Queued one synthetic regtest threshold event after verified CPU work.");
    Ok(())
}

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

/// Exercise the delivery path in a disposable local test cluster only. This test is
/// absent from all binaries. Its synthetic event is never evidence of earned work.
#[cfg(test)]
#[tokio::test]
#[ignore = "requires the disposable loopback subscription rehearsal"]
async fn simulated_delivery() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    // Arrange
    if env::var("BWG_SPLIT_NETWORK")? != "regtest" {
        return Err("requires isolated regtest".into());
    }
    let port: u16 = env::var("BWG_TEST_PORT")?.parse()?;
    let test_id = uuid::Uuid::parse_str(&env::var("BWG_TEST_ID")?)?.simple();
    let database = format!("postgres://m3_{test_id}@127.0.0.1:{port}/m3_{test_id}_adapter");
    let challenge = env::var("BWG_TEST_CHALLENGE")?;
    let pool = PgPool::connect(&database).await?;
    let outbox = PostgresAcceptedWorkOutbox::connect(&database).await?;

    // Act
    let before = synthetic::delivery_evidence(&pool, &challenge).await?;
    assert_eq!(before["realAcknowledged"], 1);
    assert_eq!(before["syntheticAcknowledged"], 0);
    let queued = synthetic::queue(&pool, &outbox, &challenge).await?;

    // Assert
    assert!(queued);
    Ok(())
}

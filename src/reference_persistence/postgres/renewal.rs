use sqlx::{Postgres, Row as _, Transaction, postgres::PgRow};

use super::PostgresReferenceRepository;
use crate::{
    challenge::ActionPolicy,
    lifecycle::{GATE_PASS_TTL_SECONDS, WORK_CHALLENGE_TTL_SECONDS},
    reference_persistence::{ReferencePersistenceError as Error, ValidatedRedemption},
    reference_service::{RenewalDelivery, RenewalStatus},
};

const WINDOW: u64 = WORK_CHALLENGE_TTL_SECONDS + GATE_PASS_TTL_SECONDS;

fn deadline(action: &PgRow) -> Result<u64, Error> {
    let created = u64::try_from(action.try_get::<i64, _>("created_at_unix_seconds")?)
        .map_err(|_| Error::InvalidPersistedData)?;
    created
        .checked_add(WINDOW)
        .ok_or(Error::InvalidPersistedData)
}

pub(super) fn validate_renewal(
    action: &PgRow,
    redemption: &ValidatedRedemption<'_>,
) -> Result<(), Error> {
    let maybe_id: Option<String> = action.try_get("renewal_challenge_id")?;
    if action.try_get::<bool, _>("renewal_closed")?
        || maybe_id.as_deref() != Some(redemption.challenge_id)
        || redemption.accepted_at_unix_seconds >= deadline(action)?
    {
        return Err(Error::ActionBindingConflict);
    }
    Ok(())
}

impl PostgresReferenceRepository {
    pub(super) async fn lookup_renewal(
        &self,
        audience: &str,
        reference: &str,
    ) -> Result<RenewalStatus, Error> {
        let mut transaction = self.pool.begin().await?;
        // Hold the same row lock as redemption until the terminal decision is durable.
        let maybe_action = sqlx::query(include_str!("queries/lock_action_for_redemption.sql"))
            .bind(audience)
            .bind(reference)
            .fetch_optional(&mut *transaction)
            .await?;
        let Some(action) = maybe_action else {
            return Ok(RenewalStatus::Unknown);
        };
        if action.try_get::<String, _>("action_policy")? != ActionPolicy::SUBSCRIPTION_RENEWAL_V1 {
            return Err(Error::ActionBindingConflict);
        }
        let result = renewal_outcome(&mut transaction, &action, audience, reference).await?;
        transaction.commit().await?;
        Ok(result)
    }
}

async fn renewal_outcome(
    transaction: &mut Transaction<'_, Postgres>,
    action: &PgRow,
    audience: &str,
    reference: &str,
) -> Result<RenewalStatus, Error> {
    let maybe_row = sqlx::query(include_str!("queries/renewal_receipt.sql"))
        .bind(audience)
        .bind(reference)
        .fetch_optional(&mut **transaction)
        .await?;
    if let Some(row) = maybe_row {
        return Ok(RenewalStatus::Consumed(RenewalDelivery {
            action_reference: reference.to_owned(),
            claimant_key_thumbprint: row.try_get("claimant_jkt")?,
            redemption_id: row.try_get("redemption_id")?,
            accepted_at_unix_seconds: u64::try_from(
                row.try_get::<i64, _>("accepted_at_unix_seconds")?,
            )
            .map_err(|_| Error::InvalidPersistedData)?,
            policy_id: ActionPolicy::SUBSCRIPTION_RENEWAL_V1,
            environment: "regtest",
        }));
    }
    let now = std::time::SystemTime::UNIX_EPOCH
        .elapsed()
        .map_err(|_| Error::InvalidPersistedData)?
        .as_secs();
    if action.try_get::<bool, _>("renewal_closed")? {
        return Ok(RenewalStatus::Expired);
    }
    if now < deadline(action)? {
        return Ok(RenewalStatus::Pending);
    }
    sqlx::query(include_str!("queries/close_renewal.sql"))
        .bind(audience)
        .bind(reference)
        .execute(&mut **transaction)
        .await?;
    Ok(RenewalStatus::Expired)
}

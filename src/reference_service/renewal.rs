use super::*;
use crate::pool_offer::verify_pool_offer_set;
use ring::hmac;

#[derive(Clone)]
pub(super) struct RenewalConfig {
    pub(super) redemption_url: AuthorityEndpointUrl,
    callback: AuthorityEndpointUrl,
    starts: bool,
}

impl Config {
    /// Enables a private regtest receiver. Turning off starts keeps delivery
    /// and reconciliation available for work already authorized.
    pub fn with_regtest_renewals(
        mut self,
        callback: String,
        starts: bool,
    ) -> Result<Self, ReferenceConfigError> {
        let Some(AccountCreationExecutor::Signup { endpoint, .. }) =
            &self.maybe_account_creation_executor
        else {
            return Err(ReferenceConfigError::InvalidServiceSecret);
        };
        let origin = endpoint
            .as_str()
            .strip_suffix("/api/internal/grants")
            .ok_or(ReferenceConfigError::InvalidAuthorityEndpoint)?;
        if callback != format!("{origin}/api/internal/renewals") {
            return Err(ReferenceConfigError::InvalidAuthorityEndpoint);
        }
        let base = self
            .redemption_url
            .as_str()
            .strip_suffix("/account-creation/redeem")
            .ok_or(ReferenceConfigError::InvalidRedemptionUrl)?;
        self.maybe_renewal = Some(RenewalConfig {
            callback: AuthorityEndpointUrl::try_from(callback)
                .map_err(|_| ReferenceConfigError::InvalidAuthorityEndpoint)?,
            redemption_url: AuthorityEndpointUrl::try_from(format!(
                "{base}/subscription-renewal/redeem"
            ))
            .map_err(|_| ReferenceConfigError::InvalidRedemptionUrl)?,
            starts,
        });
        Ok(self)
    }

    pub(crate) fn renewal_callback(&self) -> Result<&str, ReferenceApplicationError> {
        self.maybe_renewal
            .as_ref()
            .map(|config| config.callback.as_str())
            .ok_or(ReferenceApplicationError::ExecutionUnavailable)
    }

    fn authenticate_management(
        &self,
        headers: &HeaderMap,
    ) -> Result<&RenewalConfig, ReferenceServiceError> {
        let Some(AccountCreationExecutor::Signup { secret, .. }) =
            &self.maybe_account_creation_executor
        else {
            return Err(ReferenceServiceError::PrivateRequestDenied);
        };
        let presented = headers
            .get(axum::http::header::AUTHORIZATION)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.strip_prefix("Bearer "))
            .ok_or(ReferenceServiceError::PrivateRequestDenied)?;
        let key = hmac::Key::new(hmac::HMAC_SHA256, b"BWG renewal private bearer");
        let verifier = hmac::sign(&key, secret.as_bytes());
        hmac::verify(&key, presented.as_bytes(), verifier.as_ref())
            .map_err(|_| ReferenceServiceError::PrivateRequestDenied)?;
        self.maybe_renewal
            .as_ref()
            .ok_or(ReferenceServiceError::PrivateRequestDenied)
    }

    pub(super) fn check_renewal_descriptor(
        &self,
        request: &CreateChallengeRequest,
        descriptor: &WorkChallengeDescriptor,
    ) -> Result<(), ReferenceServiceError> {
        if descriptor.action_policy() != ActionPolicy::SubscriptionRenewalV1
            || descriptor.action_reference() != request.action_reference
            || descriptor.claimant_key() != request.claimant_key
            || descriptor.relying_service_audience() != self.relying_service_audience()
        {
            return Err(ReferenceServiceError::InvalidAuthorityResponse);
        }
        let signed = descriptor
            .maybe_pool_offers()
            .ok_or(ReferenceServiceError::InvalidAuthorityResponse)?;
        verify_pool_offer_set(
            signed,
            self.trusted_authority.issuer(),
            descriptor.challenge_id(),
            ActionPolicy::SubscriptionRenewalV1,
            self.trusted_authority.keys.keys(),
        )
        .map_err(|_| ReferenceServiceError::InvalidAuthorityResponse)?;
        Ok(())
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Intent {
    action_reference: String,
    claimant_key: String,
    policy_id: String,
    environment: String,
    created_at_unix_seconds: u64,
}

impl Intent {
    fn validate(&self, now: u64) -> Result<(), ReferenceServiceError> {
        check_reference(&self.action_reference)?;
        if self.environment != "regtest"
            || self.policy_id != ActionPolicy::SUBSCRIPTION_RENEWAL_V1
            || now.abs_diff(self.created_at_unix_seconds) > 30
        {
            return Err(ReferenceServiceError::InvalidRenewal);
        }
        Ok(())
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Lookup {
    action_reference: String,
}

fn check_reference(reference: &str) -> Result<(), ReferenceServiceError> {
    if reference.strip_prefix("renewal_").is_some_and(|suffix| {
        suffix.len() == 32
            && suffix
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
    }) {
        return Ok(());
    }
    Err(ReferenceServiceError::InvalidRenewal)
}

fn now() -> Result<u64, ReferenceServiceError> {
    std::time::SystemTime::UNIX_EPOCH
        .elapsed()
        .map(|duration| duration.as_secs())
        .map_err(|_| ReferenceServiceError::InternalTime)
}

pub(super) async fn create_renewal_challenge(
    State(state): State<ReferenceServiceState>,
    headers: HeaderMap,
    Json(intent): Json<Intent>,
) -> Result<(StatusCode, Json<WorkChallengeDescriptor>), ReferenceServiceError> {
    let config = state.application.config.authenticate_management(&headers)?;
    if !config.starts {
        return Err(ReferenceServiceError::PrivateRequestDenied);
    }
    intent.validate(now()?)?;
    create_challenge(
        state,
        intent.action_reference,
        intent.claimant_key,
        intent.created_at_unix_seconds,
        ActionPolicy::SubscriptionRenewalV1,
    )
    .await
}

pub(super) async fn renewal_status(
    State(state): State<ReferenceServiceState>,
    headers: HeaderMap,
    Json(lookup): Json<Lookup>,
) -> Result<Json<RenewalStatus>, ReferenceServiceError> {
    state.application.config.authenticate_management(&headers)?;
    check_reference(&lookup.action_reference)?;
    Ok(Json(
        state
            .application
            .renewal_status(&lookup.action_reference)
            .await?,
    ))
}

pub(super) async fn redeem_renewal(
    State(state): State<ReferenceServiceState>,
    Json(request): Json<RedemptionRequest>,
) -> Result<Json<RedemptionRecord>, ReferenceServiceError> {
    check_reference(&request.action_reference)?;
    Ok(Json(
        state
            .application
            .redeem(request, now()?, ProtectedActionType::SubscriptionRenewal)
            .await?,
    ))
}

pub(super) async fn lookup_renewal(
    State(state): State<ReferenceServiceState>,
    Path(reference): Path<String>,
    headers: HeaderMap,
) -> Result<Json<RedemptionRecord>, ReferenceServiceError> {
    check_reference(&reference)?;
    lookup_outcome(
        state,
        reference,
        headers,
        ProtectedActionType::SubscriptionRenewal,
    )
    .await
}

#[derive(Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub(crate) enum RenewalStatus {
    Pending,
    Unknown,
    Expired,
    Consumed(RenewalDelivery),
}

/// Used by both the worker and authenticated reconciliation after a lost reply.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RenewalDelivery {
    pub(crate) action_reference: String,
    pub(crate) claimant_key_thumbprint: String,
    pub(crate) redemption_id: String,
    pub(crate) accepted_at_unix_seconds: u64,
    pub(crate) policy_id: &'static str,
    pub(crate) environment: &'static str,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crypto_profile::{P256PublicJwk, P256PublicJwkWire, p256_jwk_thumbprint};
    use serde_json::Value;

    const VECTOR: &str = include_str!("../../conformance/bwg-0.1/subscription-renewal-v1.json");

    #[test]
    fn renewal_contract_freezes_claimant_and_callback() -> Result<(), Box<dyn std::error::Error>> {
        // Arrange
        let fixture: Value = serde_json::from_str(VECTOR)?;
        let intent: Intent = serde_json::from_value(fixture["request"].clone())?;
        let key = P256PublicJwk::try_from(serde_json::from_str::<P256PublicJwkWire>(
            &intent.claimant_key,
        )?)?;

        // Act
        let valid = intent.validate(1_700_000_000);
        let payload = serde_json::to_value(RenewalDelivery {
            action_reference: intent.action_reference,
            claimant_key_thumbprint: p256_jwk_thumbprint(&key),
            redemption_id: "redemption_0123456789abcdef0123456789abcdef".to_owned(),
            accepted_at_unix_seconds: 1_700_000_100,
            policy_id: ActionPolicy::SUBSCRIPTION_RENEWAL_V1,
            environment: "regtest",
        })?;

        // Assert
        assert!(valid.is_ok());
        assert_eq!(payload, fixture["delivery"]);
        Ok(())
    }

    #[test]
    fn renewal_requests_deny_changes_to_frozen_terms() -> Result<(), Box<dyn std::error::Error>> {
        // Arrange
        let fixture: Value = serde_json::from_str(VECTOR)?;
        for changes in fixture["invalid_requests"]
            .as_array()
            .ok_or("missing invalid requests")?
        {
            let mut request = fixture["request"].clone();
            for (key, value) in changes.as_object().ok_or("missing mutation")? {
                request[key] = value.clone();
            }

            // Act
            let accepted = serde_json::from_value::<Intent>(request)
                .is_ok_and(|intent| intent.validate(1_700_000_000).is_ok());

            // Assert
            assert!(!accepted, "accepted {changes}");
        }
        Ok(())
    }
}

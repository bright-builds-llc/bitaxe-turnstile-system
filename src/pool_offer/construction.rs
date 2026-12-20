use super::{
    HttpsUrl, OfferComponentIdentity, PayoutRequirements, PoolOffer, PoolOfferError, RewardPolicy,
};

/// Build immutable Hydrapool terms from a network, recipient, rate and TLS endpoint.
pub(crate) fn split_offer(
    privacy: &str,
    terms: &str,
    network: &str,
    endpoint: String,
    service: String,
    bps: u16,
) -> Result<PoolOffer, PoolOfferError> {
    if !(1..10_000).contains(&bps)
        || !matches!(network, "mainnet" | "regtest")
        || !crate::work_lease_authorization::valid_stratum_endpoint(&endpoint)
        || !(endpoint.starts_with("stratum+ssl://")
            || (network == "regtest" && endpoint.starts_with("stratum+tcp://127.0.0.1:")))
    {
        return Err(PoolOfferError::InvalidPoolOffer);
    }
    let mut offer = default_pool_offer(privacy, terms)?;
    let revision = ring::digest::digest(
        &ring::digest::SHA256,
        format!("hydrapool-v1|{network}|{endpoint}|{service}|{bps}").as_bytes(),
    );
    offer.offer_id = format!(
        "hydrapool_{network}_{}",
        base64::Engine::encode(
            &base64::engine::general_purpose::URL_SAFE_NO_PAD,
            revision.as_ref()
        )
    );
    offer.endpoint = endpoint;
    offer.mining_pool.component_id = "bright_builds_hydrapool".to_owned();
    offer.mining_pool.display_name = format!("Bright Builds Hydrapool ({network})");
    offer.mining_pool.version = "2.7.0-solo".to_owned();
    offer.mining_pool.source_url =
        HttpsUrl::try_from("https://github.com/bright-builds-llc/hydrapool".to_owned())?;
    if network == "regtest" {
        offer.payout_requirements.accepted_destination_types =
            vec!["bitcoin_regtest_address".to_owned()];
    }
    offer.reward_policy.selected_destination_basis_points = 10_000 - bps;
    offer.reward_policy.service_fee_basis_points = bps;
    offer.reward_policy.maybe_service_destination = Some(service);
    offer.validate()?;
    Ok(offer)
}

pub(super) fn default_pool_offer(
    privacy_terms_url: &str,
    operator_terms_url: &str,
) -> Result<PoolOffer, PoolOfferError> {
    let offer = PoolOffer {
        offer_id: "pool_offer_hydra_solo_v1".to_owned(),
        mining_pool: OfferComponentIdentity {
            component_id: "p2poolv2_hydra".to_owned(),
            display_name: "Hydra / P2Pool v2".to_owned(),
            version: "v0.12.0+8eca024bde6c2de74620dce2f9cc7fb9a544c5c0".to_owned(),
            source_url: HttpsUrl::try_from(
                "https://github.com/p2poolv2/p2poolv2/tree/8eca024bde6c2de74620dce2f9cc7fb9a544c5c0"
                    .to_owned(),
            )?,
            license: "AGPL-3.0-or-later".to_owned(),
        },
        pool_adapter: OfferComponentIdentity {
            component_id: "bwg_reference_stratum_adapter".to_owned(),
            display_name: "BWG Reference Stratum V1 Adapter".to_owned(),
            version: env!("CARGO_PKG_VERSION").to_owned(),
            source_url: HttpsUrl::try_from(
                "https://github.com/bright-builds-llc/bitaxe-turnstile-system".to_owned(),
            )?,
            license: "MIT".to_owned(),
        },
        mining_transport: "stratum_v1".to_owned(),
        endpoint: "stratum+tcp://pool.example:3333/".to_owned(),
        reward_policy: RewardPolicy {
            mode: "solo_direct_coinbase".to_owned(),
            selected_destination_basis_points: 10_000,
            pool_fee_basis_points: 0,
            service_fee_basis_points: 0,
            maybe_service_destination: None,
            accepted_work_creates_revenue_claim: false,
            creates_custodial_balance: false,
            network_valid_result: "direct_coinbase_payout".to_owned(),
        },
        payout_requirements: PayoutRequirements {
            selection_required: true,
            ephemeral_by_default: true,
            accepted_destination_types: vec![
                "bitcoin_mainnet_address".to_owned(),
                "approved_beneficiary".to_owned(),
            ],
            approved_beneficiaries: Vec::new(),
        },
        privacy_terms_url: HttpsUrl::try_from(privacy_terms_url.to_owned())?,
        operator_terms_url: HttpsUrl::try_from(operator_terms_url.to_owned())?,
    };
    offer.validate()?;
    Ok(offer)
}

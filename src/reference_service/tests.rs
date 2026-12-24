use super::*;
use crate::crypto_profile::test_support::authority_key_wires;

const VALID_SECRET: &str = "reference-secret-P9vK2mQ7xR4tY8uN3cF6wL1zA5dH0sJ";

#[test]
fn trusted_authority_rejects_invalid_issuer() -> Result<(), serde_json::Error> {
    // Arrange
    let keys = authority_key_wires()?;

    // Act
    let result = TrustedAuthority::new("http://authority.example", keys);

    // Assert
    assert!(matches!(
        result,
        Err(ReferenceConfigError::InvalidTrustedIssuer)
    ));

    Ok(())
}

#[test]
fn trusted_authority_rejects_empty_key_set() {
    // Arrange and Act
    let result = TrustedAuthority::new("https://authority.example", Vec::new());

    // Assert
    assert!(matches!(
        result,
        Err(ReferenceConfigError::InvalidTrustedKeys)
    ));
}

#[test]
fn trusted_authority_rejects_duplicate_key_ids() -> Result<(), serde_json::Error> {
    // Arrange
    let keys = authority_key_wires()?;

    // Act
    let result = TrustedAuthority::new(
        "https://authority.example",
        vec![keys[0].clone(), keys[0].clone()],
    );

    // Assert
    assert!(matches!(
        result,
        Err(ReferenceConfigError::InvalidTrustedKeys)
    ));

    Ok(())
}

#[test]
fn reference_config_rejects_insecure_remote_authority_endpoint()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let trusted = trusted_authority()?;

    // Act
    let result = Config::new(
        "http://authority.example",
        "reference-service",
        VALID_SECRET,
        "https://relying.example",
        "http://127.0.0.1:1/account-creation/redeem",
        trusted,
    );

    // Assert
    assert!(matches!(
        result,
        Err(ReferenceConfigError::InvalidAuthorityEndpoint)
    ));

    Ok(())
}

#[test]
fn reference_config_rejects_invalid_client_identifier() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let trusted = trusted_authority()?;

    // Act
    let result = Config::new(
        "https://authority.example",
        "invalid client",
        VALID_SECRET,
        "https://relying.example",
        "http://127.0.0.1:1/account-creation/redeem",
        trusted,
    );

    // Assert
    assert!(matches!(result, Err(ReferenceConfigError::InvalidClientId)));

    Ok(())
}

#[test]
fn reference_config_rejects_weak_service_secret() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let trusted = trusted_authority()?;

    // Act
    let result = Config::new(
        "https://authority.example",
        "reference-service",
        "a".repeat(43),
        "https://relying.example",
        "http://127.0.0.1:1/account-creation/redeem",
        trusted,
    );

    // Assert
    assert!(matches!(
        result,
        Err(ReferenceConfigError::InvalidServiceSecret)
    ));

    Ok(())
}

#[test]
fn outcome_lookup_window_is_configurable_and_positive() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let config = Config::new(
        "https://authority.example",
        "reference-service",
        VALID_SECRET,
        "https://relying.example",
        "http://127.0.0.1:1/account-creation/redeem",
        trusted_authority()?,
    )?;

    // Act
    let configured = config.clone().with_outcome_lookup_window_seconds(3_600)?;
    let invalid = config.with_outcome_lookup_window_seconds(0);

    // Assert
    assert_eq!(configured.outcome_lookup_window_seconds(), 3_600);
    assert!(matches!(
        invalid,
        Err(ReferenceConfigError::InvalidOutcomeLookupWindow)
    ));

    Ok(())
}

#[test]
fn expected_hashes_override_is_sent_within_standard_bounds()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let config = reference_config()?;

    // Act
    let configured = config.with_expected_hashes_override(1_u64 << 45)?;

    // Assert
    let maybe_overrides = configured.maybe_challenge_overrides();
    assert_eq!(
        maybe_overrides.map(|overrides| overrides.expected_hashes),
        Some((1_u64 << 45).to_string())
    );

    Ok(())
}

#[test]
fn expected_hashes_override_outside_standard_bounds_is_refused()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let config = reference_config()?;

    // Act
    let result = config.with_expected_hashes_override(1_u64 << 46);

    // Assert
    assert!(matches!(
        result,
        Err(ReferenceConfigError::ExpectedHashesOutsideBounds)
    ));

    Ok(())
}

#[test]
fn challenge_has_no_override_by_default() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange and Act
    let config = reference_config()?;

    // Assert
    assert!(config.maybe_challenge_overrides().is_none());

    Ok(())
}

fn reference_config() -> Result<Config, Box<dyn std::error::Error>> {
    Ok(Config::new(
        "https://authority.example",
        "reference-service",
        VALID_SECRET,
        "https://relying.example",
        "http://127.0.0.1:1/account-creation/redeem",
        trusted_authority()?,
    )?)
}

fn trusted_authority() -> Result<TrustedAuthority, Box<dyn std::error::Error>> {
    Ok(TrustedAuthority::new(
        "https://authority.example",
        authority_key_wires()?,
    )?)
}

#[test]
fn renewal_does_not_send_grant_credentials_to_a_second_origin()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let config = reference_config()?.with_signup_grants(
        "http://127.0.0.1:3101/api/internal/grants".to_owned(),
        VALID_SECRET.to_owned(),
    )?;

    // Act
    let result = config.with_regtest_renewals(
        "http://127.0.0.1:3102/api/internal/renewals".to_owned(),
        true,
    );

    // Assert
    assert!(matches!(
        result,
        Err(ReferenceConfigError::InvalidAuthorityEndpoint)
    ));
    Ok(())
}

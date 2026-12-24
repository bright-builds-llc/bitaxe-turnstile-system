use std::num::NonZeroU64;

use serde::{Serialize, Serializer};

use super::{ChallengeError, WorkRequirement, WorkRequirementOverride};
use crate::{lifecycle::WORK_CHALLENGE_TTL_SECONDS, work::CreditedWork};

const LIGHT_EXPECTED_HASHES_VALUE: u64 = 1_u64 << 42;
const STANDARD_EXPECTED_HASHES_VALUE: u64 = 1_u64 << 44;
const ELEVATED_EXPECTED_HASHES_VALUE: u64 = 1_u64 << 46;
const STANDARD_OVERRIDE_MINIMUM: u64 = 1_u64 << 43;
const STANDARD_OVERRIDE_MAXIMUM: u64 = 1_u64 << 45;

/// Stable classification of the Protected Action authorized by a Gate Pass.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProtectedActionType {
    AccountCreation,
    SubscriptionRenewal,
}

impl ProtectedActionType {
    /// Returns the stable wire identifier independent of any Action Policy revision.
    pub fn id(self) -> &'static str {
        match self {
            Self::AccountCreation => "account_creation",
            Self::SubscriptionRenewal => "subscription_renewal",
        }
    }
}

/// A policy revision from which authoritative challenge terms are derived.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActionPolicy {
    AccountCreationLightV1,
    AccountCreationStandardV1,
    AccountCreationElevatedV1,
    SubscriptionRenewalV1,
}

#[derive(Clone, Copy)]
struct ActionPolicySpec {
    policy: ActionPolicy,
    id: &'static str,
    default_expected_hashes: NonZeroU64,
    maybe_override_bounds: Option<(u64, u64)>,
    challenge_ttl_seconds: u64,
}

const ACTION_POLICY_SPECS: [ActionPolicySpec; 4] = [
    ActionPolicySpec {
        policy: ActionPolicy::AccountCreationLightV1,
        id: ActionPolicy::ACCOUNT_CREATION_LIGHT_V1,
        default_expected_hashes: NonZeroU64::new(LIGHT_EXPECTED_HASHES_VALUE)
            .expect("the Light preset is non-zero"),
        maybe_override_bounds: None,
        challenge_ttl_seconds: WORK_CHALLENGE_TTL_SECONDS,
    },
    ActionPolicySpec {
        policy: ActionPolicy::AccountCreationStandardV1,
        id: ActionPolicy::ACCOUNT_CREATION_STANDARD_V1,
        default_expected_hashes: NonZeroU64::new(STANDARD_EXPECTED_HASHES_VALUE)
            .expect("the Standard preset is non-zero"),
        maybe_override_bounds: Some((STANDARD_OVERRIDE_MINIMUM, STANDARD_OVERRIDE_MAXIMUM)),
        challenge_ttl_seconds: WORK_CHALLENGE_TTL_SECONDS,
    },
    ActionPolicySpec {
        policy: ActionPolicy::AccountCreationElevatedV1,
        id: ActionPolicy::ACCOUNT_CREATION_ELEVATED_V1,
        default_expected_hashes: NonZeroU64::new(ELEVATED_EXPECTED_HASHES_VALUE)
            .expect("the Elevated preset is non-zero"),
        maybe_override_bounds: None,
        challenge_ttl_seconds: WORK_CHALLENGE_TTL_SECONDS,
    },
    ActionPolicySpec {
        policy: ActionPolicy::SubscriptionRenewalV1,
        id: ActionPolicy::SUBSCRIPTION_RENEWAL_V1,
        default_expected_hashes: NonZeroU64::new(1_u64 << 46).expect("renewal work is non-zero"),
        maybe_override_bounds: None,
        challenge_ttl_seconds: WORK_CHALLENGE_TTL_SECONDS,
    },
];

impl ActionPolicy {
    /// Stable identifier for the immutable Light policy revision.
    pub const ACCOUNT_CREATION_LIGHT_V1: &'static str = "account-creation.light.v1";
    /// Stable identifier for the immutable Standard policy revision.
    pub const ACCOUNT_CREATION_STANDARD_V1: &'static str = "account-creation.standard.v1";
    /// Stable identifier for the immutable Elevated policy revision.
    pub const ACCOUNT_CREATION_ELEVATED_V1: &'static str = "account-creation.elevated.v1";
    /// Immutable regtest-only agreement. One pass extends one account by 30 days,
    /// with seven days of grace. A change to any term requires a new revision.
    pub const SUBSCRIPTION_RENEWAL_V1: &'static str = "subscription_renewal_v1";
    /// Every Action Policy revision published by this implementation.
    pub const ALL: [Self; 4] = [
        Self::AccountCreationLightV1,
        Self::AccountCreationStandardV1,
        Self::AccountCreationElevatedV1,
        Self::SubscriptionRenewalV1,
    ];

    /// Parses the stable identifier of a supported policy revision.
    pub fn parse(value: &str) -> Result<Self, ChallengeError> {
        ACTION_POLICY_SPECS
            .iter()
            .find(|spec| spec.id == value)
            .map(|spec| spec.policy)
            .ok_or(ChallengeError::UnknownActionPolicy)
    }

    /// Returns the stable revision identifier.
    pub fn id(self) -> &'static str {
        self.specification().id
    }

    /// Returns the stable Protected Action Type governed by this policy revision.
    pub fn protected_action_type(self) -> ProtectedActionType {
        match self {
            Self::AccountCreationLightV1
            | Self::AccountCreationStandardV1
            | Self::AccountCreationElevatedV1 => ProtectedActionType::AccountCreation,
            Self::SubscriptionRenewalV1 => ProtectedActionType::SubscriptionRenewal,
        }
    }

    /// Whether this policy requires Authority-origin WebAuthn confirmation before work starts.
    pub fn requires_trusted_confirmation(self) -> bool {
        matches!(self, Self::AccountCreationElevatedV1)
    }

    pub(super) fn work_requirement(
        self,
        maybe_override: Option<&WorkRequirementOverride>,
    ) -> Result<WorkRequirement, ChallengeError> {
        let specification = self.specification();
        let Some(work_override) = maybe_override else {
            return Ok(WorkRequirement {
                credited_work: CreditedWork::from_non_zero_u64(
                    specification.default_expected_hashes,
                ),
            });
        };
        let Some((minimum, maximum)) = specification.maybe_override_bounds else {
            return Err(ChallengeError::OverrideNotPermitted);
        };
        let expected_hashes = work_override
            .credited_work
            .try_to_u64()
            .map_err(|_| ChallengeError::InvalidExpectedHashes)?;
        if !(minimum..=maximum).contains(&expected_hashes) {
            return Err(ChallengeError::OverrideOutsideBounds);
        }
        Ok(WorkRequirement {
            credited_work: work_override.credited_work,
        })
    }

    pub(super) fn accepts(self, work_requirement: &WorkRequirement) -> bool {
        let specification = self.specification();
        let Ok(expected_hashes) = work_requirement.credited_work.try_to_u64() else {
            return false;
        };
        if expected_hashes == specification.default_expected_hashes.get() {
            return true;
        }
        specification
            .maybe_override_bounds
            .is_some_and(|(minimum, maximum)| (minimum..=maximum).contains(&expected_hashes))
    }

    /// Returns the exact default Work Requirement for this revision.
    pub fn default_expected_hashes(self) -> u64 {
        self.specification().default_expected_hashes.get()
    }

    /// Returns the inclusive exact-work override bounds when overrides are permitted.
    pub fn maybe_expected_hash_override_bounds(self) -> Option<(u64, u64)> {
        self.specification().maybe_override_bounds
    }

    /// Returns the immutable challenge lifetime for this revision.
    pub fn challenge_ttl_seconds(self) -> u64 {
        self.specification().challenge_ttl_seconds
    }

    fn specification(self) -> &'static ActionPolicySpec {
        match self {
            Self::AccountCreationLightV1 => &ACTION_POLICY_SPECS[0],
            Self::AccountCreationStandardV1 => &ACTION_POLICY_SPECS[1],
            Self::AccountCreationElevatedV1 => &ACTION_POLICY_SPECS[2],
            Self::SubscriptionRenewalV1 => &ACTION_POLICY_SPECS[3],
        }
    }
}

impl Serialize for ActionPolicy {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(self.id())
    }
}

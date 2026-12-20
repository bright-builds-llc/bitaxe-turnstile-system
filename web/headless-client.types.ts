import type { PreparedClaimantIdentity } from "./headless-key";
import type {
  WorkerController,
  WorkerControllerCapabilities,
  WorkerControllerStatus,
  WorkerLeaseGrant,
  WorkerLeaseRenewal,
} from "./worker-controller";
import type {
  WorkerLeaseAuthorizationContext,
  WorkerLeaseAuthorizationContextProvider,
} from "./worker-lease-authorization";

export type WorkChallengeInput = {
  challengeId: string;
  actionPolicy: string;
  claimantKey: string;
  expectedHashes: string;
  expiresAtUnixSeconds: number;
  trustedConsentDisclosureDigestSha256?: string;
};
export type WorkerDisclosure = {
  workerId: string;
  displayName: string;
  hashrateHs: string;
  maybePowerWatts?: number;
  /** The board this Worker is, as its signed capability reports it; disclosed only while that board is connected. */
  maybeBoard?: { model: string; revision: string };
};

export type OfferComponentDisclosure = {
  componentId: string;
  displayName: string;
  version: string;
  sourceUrl: string;
  license: string;
};

export type ApprovedBeneficiaryDisclosure = {
  beneficiaryId: string;
  displayName: string;
  termsUrl: string;
};

export type RewardPolicyDisclosure = {
  mode: "solo_direct_coinbase";
  selectedDestinationBasisPoints: number;
  poolFeeBasisPoints: number;
  serviceFeeBasisPoints: number;
  maybeServiceDestination?: string;
  acceptedWorkCreatesRevenueClaim: false;
  createsCustodialBalance: false;
  networkValidResult: "direct_coinbase_payout";
};

export type PayoutRequirementsDisclosure = {
  selectionRequired: true;
  ephemeralByDefault: true;
  acceptedDestinationTypes: readonly (
    | "bitcoin_mainnet_address"
    | "bitcoin_regtest_address"
    | "approved_beneficiary"
  )[];
  approvedBeneficiaries: readonly ApprovedBeneficiaryDisclosure[];
};

export type PoolOfferDisclosure = {
  offerId: string;
  miningPool: OfferComponentDisclosure;
  poolAdapter: OfferComponentDisclosure;
  miningTransport: "stratum_v1";
  endpoint: string;
  rewardPolicy: RewardPolicyDisclosure;
  payoutRequirements: PayoutRequirementsDisclosure;
  privacyTermsUrl: string;
  operatorTermsUrl: string;
};

export type SignedPoolOfferSetInput = {
  offers: readonly PoolOfferDisclosure[];
  signature: string;
};

export type AuthorityVerificationJwk = JsonWebKey & {
  kid: string;
  alg: "Ed25519";
  use: "sig";
  key_ops: readonly ["verify"];
};

export type AuthorityTrustInput = {
  issuer: string;
  trustedKeys: readonly AuthorityVerificationJwk[];
};

export type PoolSelectionInput =
  | {
      poolOfferId: string;
      payoutDestinationType: "bitcoin_mainnet_address" | "bitcoin_regtest_address";
      bitcoinMainnetAddress: string;
    }
  | {
      poolOfferId: string;
      payoutDestinationType: "approved_beneficiary";
      beneficiaryId: string;
    };

export type WorkConsentDisclosure = {
  challengeId: string;
  actionPolicy: string;
  expectedHashes: string;
  equivalentBinaryZeroWork: number;
  maybeDurationSeconds?: number;
  maybeEnergyWattHours?: number;
  poolOfferSetSignature: string;
  authorityIssuer: string;
  authorityKeyId: string;
  poolOffer: PoolOfferDisclosure;
  rewardPolicy: RewardPolicyDisclosure;
  payoutDestinationType: PoolSelectionInput["payoutDestinationType"];
  payoutDestination: string;
  workers: readonly WorkerDisclosure[];
  cancellationBehavior: "pause_preserves_progress_cancel_is_terminal";
  claimantWorkCeiling: string;
  clientSafetyCeiling: string;
  maybeTrustedConsentRequirement?: TrustedConsentRequirement;
};

export type WorkConsentReceipt = {
  disclosureDigestSha256: string;
  poolOfferSetSignature: string;
  maybeTrustedConsentReceipt?: string;
};

export type TrustedConsentReason = "elevated_work" | "material_pool_terms";

export type TrustedConsentRequirement = {
  reason: TrustedConsentReason;
  authorityOrigin: string;
};

export type TrustedConsentRequest = TrustedConsentRequirement & {
  challengeId: string;
  disclosureDigestSha256: string;
  poolOfferSetSignatureSha256: string;
  expiresAtUnixSeconds: number;
};

export type AuthorityClientEvent =
  | { type: "challenge_lifecycle"; state: ChallengeLifecycleState }
  | { type: "verified_progress"; acceptedHashes: string }
  | { type: "artifact_expiry"; expiresAtUnixSeconds: number };

export type HeadlessTransport = {
  start(
    maybeTrustedConsentReceipt?: string,
    maybeWorkerLeaseAuthorizationContext?: WorkerLeaseAuthorizationContext,
  ): Promise<void | WorkerLeaseGrant>;
  pause(): Promise<void>;
  resume(
    maybeWorkerLeaseAuthorizationContext?: WorkerLeaseAuthorizationContext,
  ): Promise<void | WorkerLeaseGrant>;
  cancel(): Promise<void>;
  renewWorkerLease?(
    maybeWorkerLeaseAuthorizationContext?: WorkerLeaseAuthorizationContext,
  ): Promise<WorkerLeaseRenewal>;
  subscribeAuthorityEvents(listener: (event: AuthorityClientEvent) => Promise<void>): () => void;
};

export class ConsentRequiredError extends Error {
  constructor() {
    super("Work Consent is required before Start");
    this.name = "ConsentRequiredError";
  }
}

export class WorkCeilingExceededError extends Error {
  constructor() {
    super("Work Requirement exceeds a configured work ceiling");
    this.name = "WorkCeilingExceededError";
  }
}

export class TrustedConsentRequiredError extends Error {
  constructor() {
    super("Authority-origin WebAuthn confirmation is required before Start");
    this.name = "TrustedConsentRequiredError";
  }
}

export type HeadlessClientInput = {
  challenge: WorkChallengeInput;
  claimantIdentity: PreparedClaimantIdentity;
  signedPoolOfferSet: SignedPoolOfferSetInput;
  authorityTrust: AuthorityTrustInput;
  selection: PoolSelectionInput;
  workers: readonly WorkerDisclosure[];
  claimantWorkCeiling: string;
  clientSafetyCeiling: string;
  transport: HeadlessTransport;
  maybeWorkerController?: WorkerController;
  maybeWorkerLeaseAuthorizationContext?: WorkerLeaseAuthorizationContextProvider;
  /**
   * Called once the Worker's restoration after a Cancel or an expiry is confirmed; the client sends
   * the Worker nothing more. A satisfied challenge keeps the Worker until the integrator closes.
   */
  maybeReleaseWorker?: (reason: "cancelled" | "challenge_expired") => Promise<void>;
  maybeNowUnixSeconds?: () => number;
  maybeRestoration?: {
    challengeState: "issued" | "active" | "satisfied" | "pass_issued";
  };
};

/**
 * `starting`, `pausing` and `resuming` hold while that command is in flight to the Authority and the
 * Worker, whose Start or stop can take tens of seconds; no other control command is accepted then.
 */
export type WorkControlState =
  | "awaiting_consent"
  | "ready"
  | "starting"
  | "running"
  | "pausing"
  | "paused"
  | "resuming"
  | "completed"
  | "cancelled"
  | "expired";

export type ChallengeLifecycleState =
  | "issued"
  | "active"
  | "satisfied"
  | "pass_issued"
  | "cancelled"
  | "expired";

export type LifecycleEvent =
  | {
      type: "lifecycle";
      challengeState: "issued";
      controlState: "awaiting_consent" | "ready" | "starting";
    }
  | {
      type: "lifecycle";
      challengeState: "active";
      controlState: "starting" | "running" | "pausing" | "paused" | "resuming";
    }
  | {
      type: "lifecycle";
      challengeState: "satisfied" | "pass_issued";
      controlState: "completed";
    }
  | {
      type: "lifecycle";
      challengeState: "cancelled";
      controlState: "cancelled";
    }
  | {
      type: "lifecycle";
      challengeState: "expired";
      controlState: "expired";
    };

export type ActivityEstimateInput =
  | { status: "unavailable" }
  | { status: "active"; hashrateHs: string };

export type HeadlessEvent =
  | LifecycleEvent
  | {
      type: "verified_progress";
      verifiedProgress: string;
      workRequirement: string;
      satisfied: boolean;
    }
  | ({ type: "activity_estimate" } & ActivityEstimateInput)
  | {
      /**
       * The Authority reported a terminal state. Emitted once, before any Worker restoration settles
       * and the terminal lifecycle event follows; renewals have ended.
       */
      type: "terminal_reported";
      challengeState: "satisfied" | "pass_issued" | "cancelled" | "expired";
    };

export type HeadlessClient = {
  claimantPublicJwk(): JsonWebKey;
  signClaimantProof(payload: Uint8Array): Promise<ArrayBuffer>;
  disclosure(): WorkConsentDisclosure;
  trustedConsentRequest(): TrustedConsentRequest | undefined;
  grantConsent(
    maybeTrustedConsentReceipt?: string,
    maybeSignal?: AbortSignal,
  ): Promise<WorkConsentReceipt>;
  start(): Promise<void>;
  pause(): Promise<void>;
  resume(): Promise<void>;
  cancel(): Promise<void>;
  maybeWorkerCapabilities(): WorkerControllerCapabilities | undefined;
  maybeWorkerStatus(): Promise<WorkerControllerStatus | undefined>;
  renewWorkerLease(): Promise<void>;
  subscribe(listener: (event: HeadlessEvent) => void): () => void;
  reportActivityEstimate(activity: ActivityEstimateInput): void;
  close(): Promise<void>;
};

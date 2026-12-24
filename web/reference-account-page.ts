/**
 * Reference account-creation page (Ticket 06): `bwg-core/component` on the headless
 * SDK over direct Web Serial, with the Authority and Reference Relying Service
 * served from the page's own origin. The SDK's claimant HTTP transport carries the
 * claimant routes, and the gate renews while work runs (Ticket 17). A deployment may also offer a
 * standard Stratum V1 Worker, which the claimant configures from the settings the page shows.
 */
import type { BwgWorkGateElement } from "./bwg-work-gate";
import {
  connectWebSerialHeadlessClient,
  createClaimantHttpTransport,
  createHeadlessClient,
  type AuthorityTrustInput,
  type ClaimantHttpTransport,
  type HeadlessClient,
  type HeadlessClientInput,
  type PoolOfferDisclosure,
  type WorkChallengeInput,
  type WorkerDisclosure,
} from "./headless-client";
import { confirmRenewal, relayProgress, renewalResult, RENEWAL_POLICY } from "./renewal-bridge";
import { waitForSignup } from "./signup-bridge";
import { prepareClaimantIdentity } from "./headless-key";
import { createStandardStratumWorker, type StandardStratumWorker } from "./headless-standard-worker";
import type { WebSerialWorkerControllerInput } from "./webserial-worker-controller";
import { SerialFailure } from "./worker-serial-errors";

export type ReferencePageConfig = {
  /** The one origin serving the page, the Authority and the Reference Relying Service. */
  origin: string;
  maybeManagementSignup?: boolean;
  maybeManagementRenewal?: boolean;
  authorityTrust: AuthorityTrustInput;
  workers: readonly WorkerDisclosure[];
  /** The standard Stratum V1 Worker this deployment offers beside the Bitaxe, if any. */
  maybeStandardWorker?: WorkerDisclosure;
  claimantWorkCeiling: string;
  clientSafetyCeiling: string;
  provenance: Parameters<BwgWorkGateElement["configure"]>[0]["provenance"];
};

export type ReferencePageEvent =
  | { type: "challenge_created"; challengeId: string; expiresAtUnixSeconds: number }
  | { type: "renewed" }
  | { type: "renew_failed"; message: string }
  | { type: "redeemed"; status: number; body: unknown }
  | { type: "released" }
  | { type: "release_failed"; message: string };

export type ReferencePageInput = {
  config: ReferencePageConfig;
  gate: BwgWorkGateElement;
  payoutAddress: string;
  /**
   * Production passes the real board's filter and trust; the rehearsal its fake device. The
   * challenge's continuity scope is added once a port is chosen.
   */
  worker(): Omit<WebSerialWorkerControllerInput, "continuityScope">;
  maybeOnEvent?: (event: ReferencePageEvent) => void;
};

type PreparedChallenge = {
  transport: ClaimantHttpTransport;
  selection: Parameters<ClaimantHttpTransport["selectPool"]>[0];
  actionReference: string;
  clientInput: Omit<HeadlessClientInput, "maybeWorkerController" | "maybeWorkerLeaseAuthorizationContext">;
};

/**
 * Runs from the user's "Connect Bitaxe over USB" gesture, then hands the session to the gate. The
 * chooser opens first, within the gesture; the challenge is requested only once a port is chosen.
 */
export async function connectReferenceAccountPage(input: ReferencePageInput): Promise<HeadlessClient> {
  const notify = input.maybeOnEvent ?? (() => undefined);
  let maybePrepared: PreparedChallenge | undefined;
  const client = await connectWebSerialHeadlessClient({
    worker: input.worker(),
    async prepareClient() {
      maybePrepared = await prepareChallenge(input.config, input.payoutAddress, notify);
      return maybePrepared.clientInput;
    },
  });
  if (!maybePrepared) throw new Error("the connected client has no prepared challenge");
  await startGate(input, client, maybePrepared, notify);
  return client;
}

export type StandardWorkerPageInput = Omit<ReferencePageInput, "worker">;

/**
 * Runs from the user's "Use another Stratum V1 Worker" choice: the challenge names the configured
 * standard Worker, and the page shows each lease's Stratum settings for the claimant to enter.
 */
export async function connectStandardWorkerReferencePage(
  input: StandardWorkerPageInput,
): Promise<{ client: HeadlessClient; worker: StandardStratumWorker }> {
  const maybeStandardWorker = input.config.maybeStandardWorker;
  if (!maybeStandardWorker) throw new Error("this deployment offers no standard Stratum V1 Worker");
  const notify = input.maybeOnEvent ?? (() => undefined);
  const worker = await createStandardStratumWorker();
  const prepared = await prepareChallenge(input.config, input.payoutAddress, notify);
  const client = await createHeadlessClient({
    ...prepared.clientInput,
    workers: [maybeStandardWorker],
    transport: worker.transport(prepared.transport),
    maybeWorkerLeaseAuthorizationContext: worker,
  });
  await startGate(input, client, prepared, notify);
  return { client, worker };
}

async function prepareChallenge(
  config: ReferencePageConfig,
  payoutAddress: string,
  notify: (event: ReferencePageEvent) => void,
): Promise<PreparedChallenge> {
  const identity = await prepareClaimantIdentity({ maybeIssuanceWindowSeconds: 300 });
  const descriptor = config.maybeManagementRenewal
    ? await postJson(config.origin + "/api/renewals", { claimantKey: JSON.parse(identity.claimantKey()) })
    : await postJson(config.origin + "/account-creation/challenge", { claimant_key: identity.claimantKey() });
  const challenge = challengeInput(descriptor);
  notify({
    type: "challenge_created",
    challengeId: challenge.challengeId,
    expiresAtUnixSeconds: challenge.expiresAtUnixSeconds,
  });
  const transport = createClaimantHttpTransport({
    authorityBaseUrl: config.origin,
    challengeId: challenge.challengeId,
    claimantIdentity: identity,
  });
  const offers = poolOffers(descriptor);
  if (config.maybeManagementRenewal) {
    await confirmRenewal(stringField(descriptor, "action_reference"), descriptor.relying_service_audience,
      challenge.actionPolicy, challenge.expectedHashes, offers.offers);
    if (payoutAddress === offers.offers[0]?.rewardPolicy.maybeServiceDestination) {
      throw new Error("Choose a distinct regtest destination");
    }
  } else if (challenge.actionPolicy === RENEWAL_POLICY) {
    throw new Error("Renewal work cannot authorize signup");
  }
  const selection = {
    poolOfferId: offers.offers[0]?.offerId ?? "",
    payoutDestinationType: offers.offers[0]?.offerId.startsWith("hydrapool_regtest_") ? "bitcoin_regtest_address" as const : "bitcoin_mainnet_address" as const,
    bitcoinMainnetAddress: payoutAddress,
  };
  return {
    transport,
    selection,
    actionReference: stringField(descriptor, "action_reference"),
    clientInput: {
      challenge,
      claimantIdentity: identity,
      signedPoolOfferSet: offers,
      authorityTrust: config.authorityTrust,
      selection,
      workers: config.workers,
      claimantWorkCeiling: config.claimantWorkCeiling,
      clientSafetyCeiling: config.clientSafetyCeiling,
      transport,
    },
  };
}

async function startGate(
  input: StandardWorkerPageInput,
  client: HeadlessClient,
  prepared: PreparedChallenge,
  notify: (event: ReferencePageEvent) => void,
): Promise<void> {
  const { config } = input;
  const { transport, selection, actionReference } = prepared;
  await transport.selectPool(selection);
  if (config.maybeManagementRenewal) relayProgress(client, actionReference);
  if (!config.maybeManagementRenewal && (config.maybeManagementSignup || config.origin.startsWith("https://gate.rehearsal.test:"))) {
    sessionStorage.setItem("bwg.signup." + actionReference, prepared.clientInput.claimantIdentity.keyId());
  }
  input.gate.configure({
    loadSession: async () => ({
      client,
      compatibleWorkerAvailable: true,
      redeem: async () => {
        try {
          if (config.maybeManagementRenewal) {
            return await redeem(config.origin, transport, actionReference, notify, true);
          }
          const result = await redeem(config.origin, transport, actionReference, notify);
          if (config.maybeManagementSignup) {
            await waitForSignup(prepared.clientInput.claimantIdentity, actionReference);
            await client.close();
            location.assign("/signup?actionReference=" + encodeURIComponent(actionReference));
          }
          return result;
        } finally {
          // A Gate Pass exists only once restoration is confirmed, so the port can go back to other tools.
          client.close().then(
            () => notify({ type: "released" }),
            (error: unknown) => notify({ type: "release_failed", message: String(error) }),
          );
        }
      },
    }),
    maybeOnRenewal: (outcome) =>
      notify(outcome.type === "renewed" ? outcome : { type: "renew_failed", message: outcome.message }),
    alternatives: [],
    provenance: config.provenance,
  });
}

async function redeem(
  origin: string,
  transport: ClaimantHttpTransport,
  actionReference: string,
  notify: (event: ReferencePageEvent) => void,
  renewal = false,
): Promise<{ message: string }> {
  const gatePass = await transport.gatePass();
  const redemptionUrl = origin + (renewal ? "/subscription-renewal/redeem" : "/account-creation/redeem");
  const dpopProof = await transport.gatePassDpopProof(gatePass, { method: "POST", url: redemptionUrl });
  let response: Response;
  try {
    response = await fetch(redemptionUrl, {
      method: "POST",
      redirect: "error",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ gate_pass: gatePass, dpop_proof: dpopProof, action_reference: actionReference }),
    });
  } catch (error) {
    if (renewal) return renewalResult(actionReference);
    throw error;
  }
  // Chrome can retry a POST after a dropped response. Even a rejected replay may
  // follow a successful consumption, so reconcile only this owner's exact intent.
  if (renewal) return renewalResult(actionReference, response.status);
  const body: unknown = await response.json();
  notify({ type: "redeemed", status: response.status, body });
  if (!response.ok) throw new Error(`Gate Pass redemption failed: ${response.status}`);
  return { message: "Account creation authorized." };
}

type Json = Record<string, unknown>;

function challengeInput(descriptor: Json): WorkChallengeInput {
  const requirement = record(descriptor.work_requirement, "work_requirement");
  const expiresAt = descriptor.expires_at_unix_seconds;
  if (typeof expiresAt !== "number") throw new Error("challenge expiry is missing");
  return {
    challengeId: stringField(descriptor, "challenge_id"),
    actionPolicy: stringField(descriptor, "action_policy"),
    claimantKey: stringField(descriptor, "claimant_key"),
    expectedHashes: stringField(requirement, "expected_hashes"),
    expiresAtUnixSeconds: expiresAt,
  };
}

function poolOffers(descriptor: Json): { offers: PoolOfferDisclosure[]; signature: string } {
  const set = record(descriptor.pool_offers, "pool_offers");
  if (!Array.isArray(set.offers)) throw new Error("pool offers are missing");
  return {
    offers: set.offers.map((value) => poolOffer(record(value, "pool offer"))),
    signature: stringField(set, "signature"),
  };
}

function poolOffer(offer: Json): PoolOfferDisclosure {
  const reward = record(offer.reward_policy, "reward_policy");
  const payout = record(offer.payout_requirements, "payout_requirements");
  const beneficiaries = Array.isArray(payout.approved_beneficiaries) ? payout.approved_beneficiaries : [];
  return {
    offerId: stringField(offer, "offer_id"),
    miningPool: component(record(offer.mining_pool, "mining_pool")),
    poolAdapter: component(record(offer.pool_adapter, "pool_adapter")),
    miningTransport: stringField(offer, "mining_transport") as "stratum_v1",
    endpoint: stringField(offer, "endpoint"),
    rewardPolicy: {
      ...(typeof reward.service_destination === "string" ? { maybeServiceDestination: reward.service_destination } : {}),
      mode: stringField(reward, "mode") as "solo_direct_coinbase",
      selectedDestinationBasisPoints: Number(reward.selected_destination_basis_points),
      poolFeeBasisPoints: Number(reward.pool_fee_basis_points),
      serviceFeeBasisPoints: Number(reward.service_fee_basis_points),
      acceptedWorkCreatesRevenueClaim: reward.accepted_work_creates_revenue_claim as false,
      createsCustodialBalance: reward.creates_custodial_balance as false,
      networkValidResult: stringField(reward, "network_valid_result") as "direct_coinbase_payout",
    },
    payoutRequirements: {
      selectionRequired: payout.selection_required as true,
      ephemeralByDefault: payout.ephemeral_by_default as true,
      acceptedDestinationTypes: payout.accepted_destination_types as PoolOfferDisclosure["payoutRequirements"]["acceptedDestinationTypes"],
      approvedBeneficiaries: beneficiaries.map((value) => {
        const beneficiary = record(value, "beneficiary");
        return {
          beneficiaryId: stringField(beneficiary, "beneficiary_id"),
          displayName: stringField(beneficiary, "display_name"),
          termsUrl: stringField(beneficiary, "terms_url"),
        };
      }),
    },
    privacyTermsUrl: stringField(offer, "privacy_terms_url"),
    operatorTermsUrl: stringField(offer, "operator_terms_url"),
  };
}

function component(value: Json): PoolOfferDisclosure["miningPool"] {
  return {
    componentId: stringField(value, "component_id"),
    displayName: stringField(value, "display_name"),
    version: stringField(value, "version"),
    sourceUrl: stringField(value, "source_url"),
    license: stringField(value, "license"),
  };
}

async function postJson(url: string, body: unknown): Promise<Json> {
  const response = await fetch(url, {
    redirect: "error",
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify(body),
  });
  if (!response.ok && url.endsWith("/api/renewals")) {
    throw new Error(response.status === 409 ? "Check your pending renewal in your fleet." :
      "Could not start renewal. Return to your fleet and confirm your passkey.");
  }
  if (!response.ok) throw new Error(`${url} failed: ${response.status}`);
  return record(await response.json(), url);
}

function record(value: unknown, name: string): Json {
  if (!value || typeof value !== "object" || Array.isArray(value)) throw new Error(`${name} is invalid`);
  return value as Json;
}

function stringField(value: Json, name: string): string {
  const field = value[name];
  if (typeof field !== "string") throw new Error(`${name} is missing`);
  return field;
}

/** The status line after a failed Connect: a refused site lock names what to do, anything else keeps its own text. */
export function connectFailureMessage(error: unknown): string {
  if (error instanceof SerialFailure && error.category === "already_owned") {
    return "Another tab of this site is already connected to a Bitaxe. Finish or close that tab, then connect again.";
  }
  return error instanceof Error ? error.message : "Connection failed";
}

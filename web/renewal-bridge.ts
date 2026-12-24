import type { PoolOfferDisclosure } from "./headless-client.types";

export const RENEWAL_POLICY = "subscription_renewal_v1";
export const RENEWAL_HASHES = "70368744177664";
const day = 86_400_000;

type Subscription = {
  enabled: boolean;
  policyId: string;
  expectedHashes: number;
  expiresAt: number;
  projectedExpiresAt: number;
  graceUntil: number;
  pending: null | { actionReference: string };
  receipts: { actionReference: string; expiresAt: number }[];
};

export function renewalTerms(value: Subscription): string {
  if (!value.enabled || value.policyId !== RENEWAL_POLICY ||
      String(value.expectedHashes) !== RENEWAL_HASHES ||
      !Number.isSafeInteger(value.expiresAt) || !Number.isSafeInteger(value.projectedExpiresAt) ||
      value.graceUntil !== value.expiresAt + 7 * day ||
      value.projectedExpiresAt < value.expiresAt + 30 * day) {
    throw new Error("Renewal terms are unavailable or have changed. Return to your fleet.");
  }
  return "Current expiry " + new Date(value.expiresAt).toISOString() +
    ". If accepted now, coverage extends to " + new Date(value.projectedExpiresAt).toISOString() +
    ". Your receipt will show the exact expiry.";
}

async function subscription(): Promise<Subscription> {
  const response = await fetch("/api/subscription", { cache: "no-store", redirect: "error" });
  if (!response.ok) throw new Error("Sign in to your fleet and confirm your passkey to renew.");
  return response.json();
}

export async function previewRenewal(): Promise<string> {
  const current = await subscription();
  const terms = renewalTerms(current);
  if (current.pending) throw new Error("A renewal is pending. Check its status in your fleet.");
  return terms;
}

/** Only the private, server-bound intent may select an account. Fail closed before showing Start. */
export async function confirmRenewal(
  reference: string, audience: unknown, policy: string, hashes: string, offers: readonly PoolOfferDisclosure[],
): Promise<void> {
  const current = await subscription();
  renewalTerms(current);
  const offer = offers[0];
  if (audience !== location.origin || policy !== RENEWAL_POLICY || hashes !== RENEWAL_HASHES ||
      !/^renewal_[0-9a-f]{32}$/u.test(reference) || current.pending?.actionReference !== reference ||
      offers.length !== 1 || !offer?.offerId.startsWith("hydrapool_regtest_") ||
      offer.endpoint !== "stratum+ssl://regtest.bitaxe.brightbuildsllc.us:3334/" ||
      offer.rewardPolicy.selectedDestinationBasisPoints !== 9790 ||
      offer.rewardPolicy.serviceFeeBasisPoints !== 210 || offer.rewardPolicy.poolFeeBasisPoints !== 0 ||
      !offer.rewardPolicy.maybeServiceDestination?.startsWith("bcrt1")) {
    throw new Error("Account, work or test pool terms changed. Check your fleet before trying again.");
  }
  const maybeDates = document.querySelector("#renewal-dates");
  if (maybeDates) maybeDates.textContent = renewalTerms(current);
}

/** Reconcile a lost response by reference without repeating the spend. */
export async function renewalResult(reference: string, status = 0): Promise<{ message: string }> {
  for (let attempt = 0; attempt < 20; attempt++) {
    const current = await subscription();
    const maybeReceipt = current.receipts.find(receipt => receipt.actionReference === reference);
    if (maybeReceipt) {
      return { message: "Account renewed through " + new Date(maybeReceipt.expiresAt).toISOString() +
        ". Your fleet has the receipt." };
    }
    if (current.pending?.actionReference !== reference) break;
    await new Promise(resolve => setTimeout(resolve, 750));
  }
  if (status >= 400 && status < 500) {
    throw new Error("Gate refused this proof or the pass expired. No matching receipt yet. Check your fleet.");
  }
  return { message: "Renewal has not been confirmed. Check the original attempt in your fleet before trying again." };
}

/** Mirror only the Gate's observed progress. Management owns the receipt. */
export function relayProgress(client: import("./headless-client.types").HeadlessClient, actionReference: string) {
  if (typeof BroadcastChannel === "undefined") return;
  const worker = client.disclosure().workers.map(entry => entry.displayName).join(", ");
  const channel = new BroadcastChannel("bwg.renewal.progress.v1");
  let verifiedHashes = "0";
  const send = () => channel.postMessage({ actionReference, worker, verifiedHashes });
  const timer = setInterval(send, 10_000);
  const end = () => {
    clearInterval(timer);
    channel.close();
    unsubscribe();
    window.removeEventListener("pagehide", end);
  };
  const unsubscribe = client.subscribe(event => {
    if (event.type === "verified_progress") {
      verifiedHashes = event.verifiedProgress;
      send();
    }
    if (event.type === "lifecycle" && ["expired", "cancelled", "pass_issued"].includes(event.challengeState)) end();
  });
  window.addEventListener("pagehide", end);
  send();
}

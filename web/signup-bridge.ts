import { encodeBase64Url } from "./crypto-bytes";
import { claimantIdentityAccess, restoreClaimantIdentity, type PreparedClaimantIdentity } from "./headless-key";
import { signClaimantJwt } from "./claimant-http-transport";

/** Only sign the same-origin management challenge for the redeemed action. */
export async function signSignup(actionReference: string, message: string) {
  const prefix = ["bitaxe-signup-v1", location.origin, actionReference, ""].join("\n");
  if (!/^action_[0-9a-f]{32}$/u.test(actionReference) || !message.startsWith(prefix) ||
    !/^[A-Za-z0-9_-]{43}$/u.test(message.slice(prefix.length))) throw new Error("Invalid signup challenge");
  const maybeId = sessionStorage.getItem("bwg.signup." + actionReference);
  if (!maybeId) throw new Error("Start signup in the tab that completed the Gate");
  const identity = await restoreClaimantIdentity(maybeId);
  const bytes = await identity[claimantIdentityAccess]().sign(new TextEncoder().encode(message));
  return { publicKey: identity.claimantPublicJwk(), signature: encodeBase64Url(new Uint8Array(bytes)) };
}

/** Wait for the durable grant callback before collecting an email. Never re-spend a pass. */
export async function waitForSignup(identity: PreparedClaimantIdentity, actionReference: string) {
  const url = location.origin + "/account-creation/outcomes/" + encodeURIComponent(actionReference);
  const deadline = Date.now() + 30_000;
  while (Date.now() < deadline) {
    const proof = await signClaimantJwt(identity, "bwg-outcome-proof+jwt", {
      jti: "proof_" + encodeBase64Url(crypto.getRandomValues(new Uint8Array(16))),
      iat: Math.floor(Date.now() / 1000), htm: "GET", htu: url, action_reference: actionReference,
    });
    const response = await fetch(url, {headers: { "bwg-claimant-proof": proof }, cache:"no-store", redirect:"error"});
    if (!response.ok) throw new Error("Signup outcome unavailable");
    const record = await response.json();
    if (record.action_reference !== actionReference) throw new Error("Wrong signup outcome");
    if (record.outcome?.status === "succeeded") return;
    if (record.outcome?.status !== "pending") throw new Error("Signup was not granted");
    await new Promise(resolve => setTimeout(resolve, 500));
  }
  throw new Error("Signup is still pending");
}

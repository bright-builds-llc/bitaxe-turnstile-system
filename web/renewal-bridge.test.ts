import { validRenewalDestination } from "./headless-pool-offer";
import { expect, test } from "bun:test";
import { publicRenewalRoute } from "../scripts/serve-gate-origin";
import { renewalResult, renewalTerms } from "./renewal-bridge";

const day = 86_400_000;
const expiresAt = Date.UTC(2027, 3, 30, 12);
const term = {
  enabled: true, policyId: "subscription_renewal_v1", expectedHashes: 2 ** 46,
  expiresAt, projectedExpiresAt: expiresAt + 30 * day, graceUntil: expiresAt + 7 * day,
  pending: null, receipts: [],
};

test("a renewal preserves the remaining term", () => {
  expect(renewalTerms(term)).toContain("2027-05-30T12:00:00.000Z");
});

for (const mismatch of [
  { enabled: false }, { policyId: "account-creation.standard.v1" },
  { expectedHashes: 2 ** 44 }, { graceUntil: expiresAt }, { projectedExpiresAt: expiresAt },
]) {
  test("refuses a changed subscription field " + Object.keys(mismatch)[0], () => {
    expect(() => renewalTerms({ ...term, ...mismatch })).toThrow();
  });
}

test("renewal issuance and reconciliation stay private", () => {
  const prefix = "/subscription-renewal/";
  for (const path of ["status", "challenge", "outcomes/action_" + "a".repeat(32), "redeem/../status"]) {
    expect(publicRenewalRoute(prefix + path)).toBe(false);
  }
  expect(publicRenewalRoute(prefix + "redeem")).toBe(true);
  expect(publicRenewalRoute(prefix + "outcomes/renewal_" + "a".repeat(32))).toBe(true);
});

test("checks the regtest checksum before reserving a renewal", () => {
  const destination = "bcrt1q" + "z".repeat(32) + "gyzy8e";
  expect(validRenewalDestination(destination)).toBe(true);
  expect(validRenewalDestination(destination.slice(0, -1) + "p")).toBe(false);
  expect(validRenewalDestination("bc" + destination.slice(4))).toBe(false);
});

test("a rejected browser retry checks the exact committed receipt before reporting failure", async () => {
  // Arrange
  const fetchBefore = globalThis.fetch;
  const receipts = [
    { actionReference: "another", expiresAt },
    { actionReference: "current", expiresAt: term.projectedExpiresAt },
  ];
  const requests: string[] = [];
  try {
    globalThis.fetch = Object.assign(async (url: URL | RequestInfo) => {
      requests.push(String(url));
      return Response.json({ ...term, receipts });
    }, fetchBefore);

    // Act
    const result = await renewalResult("current", 401);

    // Assert
    expect(result.message).toContain("2027-05-30T12:00:00.000Z");
    expect(requests).toEqual(["/api/subscription"]);
    await expect(renewalResult("unrelated", 401)).rejects.toThrow("No matching receipt");
  } finally {
    globalThis.fetch = fetchBefore;
  }
});

#!/usr/bin/env bun
/**
 * Same-origin front for a Gate deployment (Ticket 07). It listens on loopback over
 * plain HTTP; `tailscale serve` terminates TLS in front of it. It routes `/v0` and
 * `/.well-known` to `gate-authority` and `/account-creation` to
 * `reference-service`. It serves only the reference page, with its public config
 * filled in, that page's bundle, and the policy pages the consent screen and
 * discovery document link (Ticket 19). It also answers `/healthz`, `/readyz` and
 * `/provenance` (Ticket 24); every other path is 404.
 *
 * Environment: BWG_FRONT_PORT, BWG_FRONT_GATE and BWG_FRONT_REFERENCE (http
 * base URLs), and BWG_FRONT_PAGE_CONFIG_FILE (the page config JSON). Optional:
 * BWG_FRONT_STRATUM_PROBE (Hydra's loopback HOST:PORT) with BWG_FRONT_STRATUM_PROBE_USER
 * (the operator's solo address) for readiness, and BWG_FRONT_PROVENANCE_FILE.
 */
import { readFile } from "node:fs/promises";
import { basename, resolve } from "node:path";

import {
  applicationHealth,
  cachedProbe,
  probeMiningJob,
  readiness,
  type ApplicationHealth,
  type MiningJobReadiness,
} from "./deployment-health";

const repositoryRoot = resolve(import.meta.dir, "..");
const PAGE_PATH = "/reference/account-creation.html";
const RENEWAL_PAGE = "/reference/subscription-renewal.html";

/** Private issuance and reconciliation are strictly loopback service calls. */
export function publicRenewalRoute(pathname: string): boolean {
  return /^\/subscription-renewal\/(redeem|outcomes\/renewal_[0-9a-f]{32})$/u.test(pathname);
}

const BUNDLE_PREFIX = "/dist/reference-page/";
const CONFIG_PLACEHOLDER = '<script type="application/json" id="bwg-reference-config">null</script>';
const authorityPaths = /^\/(v0|\.well-known)(\/|$)/u;
const referencePaths = /^\/account-creation(\/|$)/u;

/** The policy pages the launcher's `BWG_*_URL` settings name, by exact path. */
export const POLICY_PAGES: Readonly<Record<string, string>> = Object.freeze({
  "/policies/operator": "reference/policies/operator.html",
  "/privacy": "reference/policies/privacy.html",
  "/terms": "reference/policies/terms.html",
});

/** The repository-relative file for a policy path; any other spelling of a path is not one. */
export function policyPageFile(pathname: string): string | undefined {
  return Object.hasOwn(POLICY_PAGES, pathname) ? POLICY_PAGES[pathname] : undefined;
}

/** Fills the page's config element; `<` is escaped so the JSON cannot close the script. */
export function fillPageConfig(html: string, configJson: string): string {
  if (!html.includes(CONFIG_PLACEHOLDER)) throw new Error("the page has no empty config element");
  const safeJson = JSON.stringify(JSON.parse(configJson)).replaceAll("<", "\\u003c");
  return html.replace(
    CONFIG_PLACEHOLDER,
    `<script type="application/json" id="bwg-reference-config">${safeJson}</script>`,
  );
}

export type OperationalChecks = {
  health(): Promise<ApplicationHealth>;
  miningJob(): Promise<MiningJobReadiness>;
  maybeProvenance?: string;
};

/** Health, readiness and provenance, or undefined for any other path. Failing checks answer 503. */
export async function operationalResponse(pathname: string, checks: OperationalChecks): Promise<Response | undefined> {
  const json = (body: unknown, status: number) =>
    new Response(JSON.stringify(body), {
      status,
      headers: { "content-type": "application/json", "cache-control": "no-store" },
    });
  if (pathname === "/healthz") {
    const health = await checks.health();
    return json(health, health.status === "available" ? 200 : 503);
  }
  if (pathname === "/readyz") {
    const [health, miningJob] = await Promise.all([checks.health(), checks.miningJob()]);
    const verdict = readiness(health, miningJob);
    return json(verdict, verdict.ready ? 200 : 503);
  }
  if (pathname === "/provenance") {
    if (checks.maybeProvenance === undefined) return new Response("not found", { status: 404 });
    return json(JSON.parse(checks.maybeProvenance), 200);
  }
  return undefined;
}

/** The mining probe the environment configures, cached for 30 s; "unconfigured" without one. */
function miningProbe(): () => Promise<MiningJobReadiness> {
  const maybeAddress = process.env.BWG_FRONT_STRATUM_PROBE;
  const maybeUser = process.env.BWG_FRONT_STRATUM_PROBE_USER;
  if (!maybeAddress || !maybeUser) return async () => "unconfigured";
  const separator = maybeAddress.lastIndexOf(":");
  const pool = { host: maybeAddress.slice(0, separator), port: Number(maybeAddress.slice(separator + 1)) };
  return cachedProbe(() => probeMiningJob(pool, maybeUser, 10_000), 30_000);
}

async function forward(service: string, request: Request, url: URL): Promise<Response> {
  const headers = new Headers(request.headers);
  headers.delete("host");
  const upstream = await fetch(`${service}${url.pathname}${url.search}`, {
    method: request.method,
    headers,
    body: ["GET", "HEAD"].includes(request.method) ? null : await request.arrayBuffer(),
    redirect: "manual",
  });
  return new Response(upstream.body, { status: upstream.status, headers: upstream.headers });
}

async function bundleFile(pathname: string): Promise<Response> {
  const name = pathname.slice(BUNDLE_PREFIX.length);
  if (name !== basename(name) || name.startsWith(".")) return new Response("not found", { status: 404 });
  const file = Bun.file(resolve(repositoryRoot, "dist/reference-page", name));
  if (!(await file.exists())) return new Response("not found", { status: 404 });
  return new Response(file);
}

function required(name: string): string {
  const value = process.env[name];
  if (!value) throw new Error(`${name} is required`);
  return value;
}

if (import.meta.main) {
  const gate = required("BWG_FRONT_GATE");
  const reference = required("BWG_FRONT_REFERENCE");
  const port = Number(required("BWG_FRONT_PORT"));
  const config = await readFile(required("BWG_FRONT_PAGE_CONFIG_FILE"), "utf8");
  const maybeRenewalPage = JSON.parse(config).maybeManagementRenewal === true
    ? fillPageConfig(await readFile(resolve(repositoryRoot, "." + RENEWAL_PAGE), "utf8"), config)
    : undefined;
  const page = fillPageConfig(
    await readFile(resolve(repositoryRoot, `.${PAGE_PATH}`), "utf8"),
    config,
  );
  const maybeProvenanceFile = process.env.BWG_FRONT_PROVENANCE_FILE;
  const checks: OperationalChecks = {
    health: () => applicationHealth(fetch, gate, reference),
    miningJob: miningProbe(),
    ...(maybeProvenanceFile ? { maybeProvenance: await readFile(maybeProvenanceFile, "utf8") } : {}),
  };
  Bun.serve({
    hostname: "127.0.0.1",
    port,
    idleTimeout: 0,
    async fetch(request) {
      const url = new URL(request.url);
      if (authorityPaths.test(url.pathname)) return await forward(gate, request, url);
      if (referencePaths.test(url.pathname) || (maybeRenewalPage && publicRenewalRoute(url.pathname))) return await forward(reference, request, url);
      if (request.method !== "GET" && request.method !== "HEAD") {
        return new Response("method not allowed", { status: 405 });
      }
      const maybeOperational = await operationalResponse(url.pathname, checks);
      if (maybeOperational) return maybeOperational;
      if (url.pathname === "/") return new Response(null, { status: 302, headers: { location: PAGE_PATH } });
      if (url.pathname === PAGE_PATH || (maybeRenewalPage && url.pathname === RENEWAL_PAGE)) {
        return new Response(url.pathname === PAGE_PATH ? page : maybeRenewalPage, {
          headers: { "content-type": "text/html; charset=utf-8", "cache-control": "no-store" },
        });
      }
      const maybePolicyFile = policyPageFile(url.pathname);
      if (maybePolicyFile) {
        return new Response(Bun.file(resolve(repositoryRoot, maybePolicyFile)), {
          headers: { "content-type": "text/html; charset=utf-8" },
        });
      }
      if (url.pathname === "/reference/signup-bridge.js") return await bundleFile(BUNDLE_PREFIX + "signup-bridge.js");
      if (url.pathname.startsWith(BUNDLE_PREFIX)) return await bundleFile(url.pathname);
      return new Response("not found", { status: 404 });
    },
  });
  process.stdout.write(`${port}\n`);
}

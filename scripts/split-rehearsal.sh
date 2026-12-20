#!/usr/bin/env bash
# The caller and hydra-regtest-stack.sh own the shared shell variables.
# shellcheck disable=SC2034,SC2154
# Private regtest stack, distinct from the original zero-fee release.
set -euo pipefail

start_split_pool() {
  local provenance="$repo_root/integration/hydra-solo/provenance.json"
  bitcoin_version=$(jq -er '.bitcoinCore.version' "$provenance")
  bitcoin_source_url=$(jq -er '.bitcoinCore.sourceUrl' "$provenance")
  bitcoin_source_digest=$(jq -er '.bitcoinCore.sha256' "$provenance")
  stratum_port=$(free_port)
  p2p_port=$(free_port)
  api_port=$(free_port)
  install_pinned_bitcoin_core
  start_regtest_stack
  require_pruned_without_txindex
  [[ "$(bitcoin_rpc getblockchaininfo | jq -r .chain)" == regtest ]]
  payout_address=$(bitcoin_rpc getnewaddress "" bech32)
  service_address=$(bitcoin_rpc getnewaddress "" bech32m)
  render_hydra_config "$repo_root/integration/hydra-solo/config.toml.template" "$integration_root"
  awk -v service="$service_address" '
    /^(require_job_admission|job_admission_timeout_ms|job_admission_max_concurrency|block_submission_timeout_ms) =/ { next }
    { print }
    /^\[stratum\]$/ {
      print "solo_split = true"
      print "regtest_scaled_difficulty = true"
      print "fee = 210"
      printf "fee_address = \"%s\"\n", service
    }' "$config_path" >"$config_path.new"
  mv "$config_path.new" "$config_path"
  RUST_LOG=p2poolv2_lib::stratum::server=info P2POOL_BITCOINRPC__USERNAME="$rpc_user" P2POOL_BITCOINRPC__PASSWORD="$rpc_password" \
    "$BWG_REHEARSAL_HYDRAPOOL" --config "$config_path" >"$integration_root/hydra-1.log" 2>&1 &
  hydra_pid=$!
  wait_for_port "$stratum_port"
  require_advertised_difficulty
}

start_management() {
  management_port=$(free_port)
  grant_secret=$(openssl rand -hex 32)
  management_base="http://127.0.0.1:$management_port"
  (
    cd "$BWG_REHEARSAL_MANAGEMENT"
    exec env -i PATH="$PATH" HOME="$HOME" BWG_GRANT_SECRET="$grant_secret" \
      PORT="$management_port" PUBLIC_ORIGIN="$origin" DB_PATH="$integration_root/management.sqlite" \
      bun --no-env-file --no-install src/main.ts
  ) >"$integration_root/management.log" 2>&1 &
  management_pid=$!
  wait_for_port "$management_port"
}

check_management_signup() {
  "$playwright_cli" -s="$session_name" run-code \
    --filename "$repo_root/scripts/verify-signup-rehearsal.mjs" >"$integration_root/signup.log"
  grep -qx '"signup: queued"' "$integration_root/signup.log"
  bun scripts/rehearsal-mailbox.ts "$integration_root/management.sqlite" "$integration_root/verify.mjs"
  "$playwright_cli" -s="$session_name" run-code \
    --filename "$integration_root/verify.mjs" >"$integration_root/private-result"
  grep -qx '"signup: verified"' "$integration_root/private-result"
  printf 'Verified one email through the rehearsal mailbox and reached passkey enrollment\n'
}

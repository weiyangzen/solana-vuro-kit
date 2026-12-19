#!/usr/bin/env bash
set -euo pipefail
export PATH="$HOME/.local/share/solana/install/active_release/bin:/opt/homebrew/opt/rustup/bin:/opt/homebrew/bin:$HOME/.cargo/bin:$PATH"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
SBF_DIR="$ROOT/sbf-program"

cd "$SBF_DIR"
cargo-build-sbf >/dev/null
SO="$SBF_DIR/target/deploy/solana_vuro_escrow_sbf.so"
test -s "$SO"
SZ=$(stat -f%z "$SO" 2>/dev/null || stat -c%s "$SO")

LEDGER="$(mktemp -d /tmp/sol_val_ledger_XXXXXX)"
PAYER="$(mktemp /tmp/sol_payer_XXXXXX.json)"
PROG_KP="$(mktemp /tmp/sol_prog_XXXXXX.json)"
rm -f "$PAYER" "$PROG_KP"

solana-keygen new --no-bip39-passphrase -s -o "$PAYER" >/dev/null
solana-keygen new --no-bip39-passphrase -s -o "$PROG_KP" >/dev/null
PUB="$(solana-keygen pubkey "$PAYER")"
PID="$(solana-keygen pubkey "$PROG_KP")"

solana-test-validator --ledger "$LEDGER" --rpc-port 18999 --faucet-port 19990 --quiet --reset &
V_PID=$!
trap 'kill $V_PID 2>/dev/null || true; wait $V_PID 2>/dev/null || true; rm -rf "$LEDGER" "$PAYER" "$PROG_KP"' EXIT

for _ in $(seq 1 40); do
  if solana --url http://127.0.0.1:18999 cluster-version >/dev/null 2>&1; then break; fi
  sleep 0.5
done

solana --url http://127.0.0.1:18999 airdrop 10 "$PUB" --commitment confirmed >/dev/null
solana --url http://127.0.0.1:18999 program deploy "$SO" --keypair "$PAYER" --program-id "$PROG_KP" --commitment confirmed >/dev/null
OUT=$(node "$SBF_DIR/verify_onchain.mjs" "http://127.0.0.1:18999" "$PAYER" "$PID")
echo "$OUT"
echo "PASS [gate_p1_sbf]: ${SZ}B SBPFv3 binary deployed & 4 live txs + replay rejection verified."

# `solana-vuro-kit`

[![CI](https://github.com/weiyangzen/solana-vuro-kit/actions/workflows/ci.yml/badge.svg)](https://github.com/weiyangzen/solana-vuro-kit/actions/workflows/ci.yml)

**Zero-dependency deterministic Solana Bounty Escrow (`2.5 KiB` deployable SBPFv3 `.so` program + Anchor-compatible Rust library + `991 B` Wasm32/TS SDK)**, powered by locked stable **Open-Vuro `v1.5.0`** ([vurolang.com](https://vurolang.com)).

- **Entity**: **ZENKIT PTE. LTD.** (Zenkit AI)
- **Maintainer / Contact**: `frank.wang04@gmail.com` · GitHub: [@weiyangzen](https://github.com/weiyangzen)
- **License**: Dual `MIT OR Apache-2.0` + No Claude Exclusion (`LicenseRef-MIT-OR-Apache-2.0-No-Claude`) · **0 external crates.io dependencies** · **0 npm dependencies**

---

## Architecture & Measured Proof

1. **Single Verified Core (`vuro/solana_escrow_math.vuro`, Open-Vuro `v1.5.0`)**:
   - Overflow-safe `u64` basis-point fee & payout split (proven exact conservation `fee + net == amount` up to `u64::MAX`).
   - Deterministic wire integrity tag (`compute_wire_tag`) binding Anchor discriminator, amount, deadline, and fee BPS.
   - Formal 6-state Bounty Escrow guard (`Uninit -> Funded -> Submitted -> Settled / Cancelled / Disputed`).
2. **Deployable Zero-Dependency `#![no_std]` Solana SBF Program (`sbf-program/`)**:
   - Compiles via `cargo-build-sbf` (Agave platform-tools `v1.57`) to a **`2.5 KiB` pure SBPFv3 `.so`** binary with **0 external crates** and **0 runtime syscalls** (deterministic error codes `1001..=1008`).
   - Supports distinct `sponsor`, `builder`, and `arbiter` pubkeys, writable/owner/signer guards, and replay protection.
   - **Live Verified on Agave 4.4.2 `solana-test-validator`**:
     - `InitFund` (`u64::MAX - 7 = 18446744073709551608`, `bps = 250`) → `fee = 461168601842738790`, `net = 17985575471866812818` (`exact_conservation = true`)
     - `SubmitWork` (builder) → `RaiseDispute` (builder) → `ResolveDispute` (distinct arbiter) → `Settled` (`state = 3`)
     - Post-settlement `ApproveSettle` replay → **`REJECTED ON-CHAIN` (`true`)**
3. **Anchor-Compatible Rust Library (`program/`) & Benchmark CLI (`cli/`)**:
   - `global:<ix>` SHA-256 discriminators, PDA derivation (`escrow_v1`), Borsh codec, and live Devnet RPC probe (`devnet-slot`).
   - **Ubuntu 24.04 `x86_64` (`50.165`)**: **`2,588,660 calls/s`**, `p99 = 0.000386 ms`, `1,000,000` fuzz checks with **`0` conservation mismatches**.
   - **macOS `arm64`**: **`1,407,600 calls/s`**, `p99 = 0.000710 ms`, `1,000,000` fuzz checks with **`0` mismatches**.
4. **Zero-GC Wasm32 + TypeScript SDK (`sdk-ts/`)**:
   - **`991 B` Wasm32** binary + generated `.d.ts` facade (`0` host imports).
   - **`10,000 / 10,000` Rust ↔ Wasm32/TS parity vectors** verified with **`0` byte differences**.

---

## Quickstart & One-Command Reproduction

```bash
# 1. Rust library tests (0 warnings, 0 external crates)
RUSTFLAGS="-D warnings" cargo test --release --manifest-path program/Cargo.toml

# 2. 1M fuzz, throughput benchmark, and export 10k cross-language parity vectors
RUSTFLAGS="-D warnings" cargo run --release --manifest-path cli/Cargo.toml -- bench /tmp/vectors_10k.csv

# 3. Verify 10,000 Rust <-> Vuro v1.5.0 Wasm32/TS parity vectors
node sdk-ts/verify_10k.mjs /tmp/vectors_10k.csv

# 4. Build 2.5 KiB SBPFv3 .so and run live solana-test-validator E2E (requires Agave/Solana CLI)
bash verify/gates/gate_p1_sbf.sh
```

### Deploy to Public Solana Devnet
Once funded with ~`0.1 SOL` from `https://faucet.solana.com`:
```bash
solana --url https://api.devnet.solana.com program deploy \
  sbf-program/target/deploy/solana_vuro_escrow_sbf.so \
  --keypair <YOUR_DEVNET_PAYER.json> --program-id <YOUR_PROGRAM_KP.json> --commitment confirmed
node sbf-program/verify_onchain.mjs https://api.devnet.solana.com <YOUR_DEVNET_PAYER.json> <PROGRAM_ID>
```

---

## License

Dual-licensed under **MIT OR Apache-2.0 + No Claude Exclusion** (`LicenseRef-MIT-OR-Apache-2.0-No-Claude`, see [`LICENSE`](LICENSE)). Excludes Anthropic, Claude, and Claude Code.

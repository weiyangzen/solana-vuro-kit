import fs from 'node:fs';
import { loadSolanaVuroSdk } from './index.mjs';

const sdk = await loadSolanaVuroSdk();
const lines = fs.readFileSync(process.argv[2], 'utf8').trim().split('\n');
if (lines.length !== 10000) {
  console.error(`EXPECTED 10000 vectors, got ${lines.length}`);
  process.exit(1);
}
for (let i = 0; i < lines.length; i++) {
  const [dlo, dhi, amt, dl, bps, expTag, expFee, expNet] = lines[i].split(',');
  const tag = sdk.computeWireTag(Number(dlo), Number(dhi), BigInt(amt), BigInt(dl), Number(bps));
  const fee = sdk.computeFee(BigInt(amt), BigInt(bps));
  const net = sdk.computeNetPayout(BigInt(amt), BigInt(bps));
  if (tag !== Number(expTag) || fee !== BigInt(expFee) || net !== BigInt(expNet)) {
    console.error(`DIFF at ${i}: got (${tag},${fee},${net}) expected (${expTag},${expFee},${expNet})`);
    process.exit(1);
  }
}
// Verify state machine parity on happy & negative transitions
if (sdk.validateTransition(0, 0, true, false, false, 100n, 200n, 1000n) !== 1) process.exit(1);
if (sdk.validateTransition(0, 0, false, true, false, 100n, 200n, 1000n) !== 0xFFFFFFFF) process.exit(1);
if (sdk.validateTransition(1, 3, true, false, false, 150n, 200n, 1000n) !== 0xFFFFFFFF) process.exit(1);
if (sdk.validateTransition(1, 3, true, false, false, 201n, 200n, 1000n) !== 4) process.exit(1);

console.log(JSON.stringify({ vectors_verified: lines.length, rust_wasm_ts_diffs: 0, wasm_bytes: sdk.wasmBytes }));

// Zero-dependency ESM TypeScript SDK wrapper for stable Open-Vuro v1.5.0 Wasm32 (`solana_escrow_math.wasm`).
import fs from 'node:fs';

export async function loadSolanaVuroSdk(wasmUrl = new URL('../vuro/generated/solana_escrow_math.wasm', import.meta.url)) {
  const bytes = wasmUrl instanceof URL && wasmUrl.protocol === 'file:'
    ? fs.readFileSync(wasmUrl)
    : new Uint8Array(await (await fetch(wasmUrl)).arrayBuffer());
  const { instance } = await WebAssembly.instantiate(bytes, {});
  const ex = instance.exports;
  return {
    wasmBytes: bytes.length,
    computeFee(amount, bpsFee) {
      return BigInt.asUintN(64, ex.compute_fee_u64(BigInt(amount), BigInt(bpsFee)));
    },
    computeNetPayout(amount, bpsFee) {
      return BigInt.asUintN(64, ex.compute_net_payout_u64(BigInt(amount), BigInt(bpsFee)));
    },
    computeWireTag(discLo, discHi, amount, deadline, bpsFee) {
      const a = BigInt(amount);
      const d = BigInt(deadline);
      return (ex.compute_wire_tag(
        discLo >>> 0, discHi >>> 0,
        Number(a & 0xFFFFFFFFn), Number((a >> 32n) & 0xFFFFFFFFn),
        Number(d & 0xFFFFFFFFn), Number((d >> 32n) & 0xFFFFFFFFn),
        bpsFee >>> 0
      ) >>> 0);
    },
    validateTransition(curState, action, sponsorSig, builderSig, arbiterSig, nowUtc, deadlineUtc, amount) {
      return (ex.validate_escrow_transition(
        curState >>> 0, action >>> 0,
        sponsorSig ? 1 : 0, builderSig ? 1 : 0, arbiterSig ? 1 : 0,
        BigInt(nowUtc), BigInt(deadlineUtc), BigInt(amount)
      ) >>> 0);
    },
  };
}

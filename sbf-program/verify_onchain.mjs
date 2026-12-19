// SPDX-License-Identifier: MIT OR Apache-2.0
// Zero-dependency Node.js Solana RPC On-Chain Integration Verifier for `solana_vuro_escrow_sbf.so`.
// Uses ONLY built-in `crypto` (Ed25519) and `fetch` — zero npm packages!

import crypto from "node:crypto";
import fs from "node:fs";

const ALPHABET = "123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz";
function base58Encode(bytes) {
  let digits = [0];
  for (const byte of bytes) {
    let carry = byte;
    for (let i = 0; i < digits.length; i++) {
      carry += digits[i] << 8;
      digits[i] = carry % 58;
      carry = (carry / 58) | 0;
    }
    while (carry > 0) {
      digits.push(carry % 58);
      carry = (carry / 58) | 0;
    }
  }
  let out = "";
  for (const byte of bytes) { if (byte === 0) out += "1"; else break; }
  for (let i = digits.length - 1; i >= 0; i--) out += ALPHABET[digits[i]];
  return out;
}
function base58Decode(str) {
  let bytes = [0];
  for (const ch of str) {
    const val = ALPHABET.indexOf(ch);
    if (val < 0) throw new Error("Invalid base58 char: " + ch);
    let carry = val;
    for (let i = 0; i < bytes.length; i++) {
      carry += bytes[i] * 58;
      bytes[i] = carry & 0xff;
      carry >>= 8;
    }
    while (carry > 0) {
      bytes.push(carry & 0xff);
      carry >>= 8;
    }
  }
  const lead = [];
  for (const ch of str) { if (ch === "1") lead.push(0); else break; }
  return Buffer.concat([Buffer.from(lead), Buffer.from(bytes.reverse())]);
}

function encodeCompactU16(n) {
  const out = [];
  let v = n;
  for (;;) {
    let elem = v & 0x7f;
    v >>= 7;
    if (v === 0) { out.push(elem); break; }
    out.push(elem | 0x80);
  }
  return Buffer.from(out);
}

// Convert Solana CLI keypair JSON (64-byte array: 32 seed + 32 pubkey) to Node Ed25519 KeyObject
function loadKeypair(path) {
  const arr = JSON.parse(fs.readFileSync(path, "utf8"));
  const raw = Buffer.from(arr);
  const seed = raw.subarray(0, 32);
  const pub = raw.subarray(32, 64);
  // PKCS#8 DER prefix for Ed25519 private key
  const pkcs8Prefix = Buffer.from("302e020100300506032b657004220420", "hex");
  const privKey = crypto.createPrivateKey({ key: Buffer.concat([pkcs8Prefix, seed]), format: "der", type: "pkcs8" });
  return { pub, pub58: base58Encode(pub), privKey };
}

function newRandomKeypair() {
  const { publicKey, privateKey } = crypto.generateKeyPairSync("ed25519");
  const spki = publicKey.export({ format: "der", type: "spki" });
  const pub = spki.subarray(spki.length - 32);
  return { pub, pub58: base58Encode(pub), privKey: privateKey };
}

async function rpc(url, method, params = []) {
  const r = await fetch(url, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ jsonrpc: "2.0", id: 1, method, params }),
  });
  const j = await r.json();
  if (j.error) throw new Error(`${method} RPC error: ${JSON.stringify(j.error)}`);
  return j.result;
}

// Build & sign a legacy Solana transaction with explicit ordered account keys
async function sendLegacyTx(rpcUrl, feePayer, allSigners, blockhash, accountKeys, isWritableMap, isSignerMap, ixs) {
  const numReqSigs = accountKeys.filter((k) => isSignerMap.get(k.pub58)).length;
  const numRoSigned = accountKeys.filter((k) => isSignerMap.get(k.pub58) && !isWritableMap.get(k.pub58)).length;
  const numRoUnsigned = accountKeys.filter((k) => !isSignerMap.get(k.pub58) && !isWritableMap.get(k.pub58)).length;
  const idxOf = new Map(accountKeys.map((k, i) => [k.pub58, i]));

  const parts = [
    Buffer.from([numReqSigs, numRoSigned, numRoUnsigned]),
    encodeCompactU16(accountKeys.length),
    ...accountKeys.map((k) => k.pub),
    base58Decode(blockhash),
    encodeCompactU16(ixs.length),
  ];
  for (const ix of ixs) {
    parts.push(Buffer.from([idxOf.get(ix.programId)]));
    parts.push(encodeCompactU16(ix.accounts.length));
    parts.push(Buffer.from(ix.accounts.map((a) => idxOf.get(a))));
    parts.push(encodeCompactU16(ix.data.length));
    parts.push(ix.data);
  }
  const msg = Buffer.concat(parts);

  const signerByPub = new Map(allSigners.map((s) => [s.pub58, s]));
  const sigs = [];
  for (let i = 0; i < numReqSigs; i++) {
    const s = signerByPub.get(accountKeys[i].pub58);
    if (!s) throw new Error("Missing signer for " + accountKeys[i].pub58);
    sigs.push(crypto.sign(null, msg, s.privKey));
  }
  const wire = Buffer.concat([encodeCompactU16(sigs.length), ...sigs, msg]);
  const sig58 = await rpc(rpcUrl, "sendTransaction", [wire.toString("base64"), { encoding: "base64", skipPreflight: false, preflightCommitment: "confirmed" }]);

  // Poll confirmation
  for (let i = 0; i < 40; i++) {
    const st = await rpc(rpcUrl, "getSignatureStatuses", [[sig58]]);
    const v = st.value?.[0];
    if (v) {
      if (v.err) throw new Error(`Tx ${sig58} failed: ${JSON.stringify(v.err)}`);
      if (v.confirmationStatus === "confirmed" || v.confirmationStatus === "finalized") {
        return { sig: sig58, slot: v.slot, status: v.confirmationStatus };
      }
    }
    await new Promise((res) => setTimeout(res, 250));
  }
  throw new Error("Tx confirmation timeout: " + sig58);
}

const SYSTEM_PROGRAM = { pub: Buffer.alloc(32, 0), pub58: "11111111111111111111111111111111" };

async function main() {
  const [rpcUrl, keypairPath, programIdStr] = process.argv.slice(2);
  if (!rpcUrl || !keypairPath || !programIdStr) {
    console.error("Usage: node verify_onchain.mjs <rpc_url> <payer_keypair.json> <program_id>");
    process.exit(2);
  }
  const payer = loadKeypair(keypairPath);
  const escrow = newRandomKeypair();
  const builder = newRandomKeypair();
  const arbiter = newRandomKeypair();
  const program = { pub: base58Decode(programIdStr), pub58: programIdStr };

  const space = 160n;
  const rent = BigInt(await rpc(rpcUrl, "getMinimumBalanceForRentExemption", [Number(space)]));

  // Build CreateAccount instruction data (SystemProgram index 0, u64 lamports, u64 space, 32-byte owner)
  const createData = Buffer.alloc(4 + 8 + 8 + 32);
  createData.writeUInt32LE(0, 0);
  createData.writeBigUInt64LE(rent, 4);
  createData.writeBigUInt64LE(space, 12);
  program.pub.copy(createData, 20);

  // InitFund ix: action=0, amount=u64::MAX - 7, deadline=1800000000, now=1700000000, bps=250
  const testAmount = 18446744073709551608n;
  const initData = Buffer.alloc(27);
  initData[0] = 0;
  initData.writeBigUInt64LE(testAmount, 1);
  initData.writeBigUInt64LE(1800000000n, 9);
  initData.writeBigUInt64LE(1700000000n, 17);
  initData.writeUInt16LE(250, 25);

  const bh1 = (await rpc(rpcUrl, "getLatestBlockhash", [{ commitment: "confirmed" }])).value.blockhash;
  const acctOrder1 = [payer, escrow, SYSTEM_PROGRAM, program, builder, arbiter];
  const wMap1 = new Map([[payer.pub58, true], [escrow.pub58, true], [SYSTEM_PROGRAM.pub58, false], [program.pub58, false], [builder.pub58, false], [arbiter.pub58, false]]);
  const sMap1 = new Map([[payer.pub58, true], [escrow.pub58, true], [SYSTEM_PROGRAM.pub58, false], [program.pub58, false], [builder.pub58, false], [arbiter.pub58, false]]);
  const tx1 = await sendLegacyTx(rpcUrl, payer, [payer, escrow], bh1, acctOrder1, wMap1, sMap1, [
    { programId: SYSTEM_PROGRAM.pub58, accounts: [payer.pub58, escrow.pub58], data: createData },
    { programId: program.pub58, accounts: [escrow.pub58, payer.pub58, builder.pub58, arbiter.pub58], data: initData },
  ]);

  // Verify on-chain account state after InitFund
  const readEscrow = async () => {
    const info = await rpc(rpcUrl, "getAccountInfo", [escrow.pub58, { encoding: "base64", commitment: "confirmed" }]);
    const buf = Buffer.from(info.value.data[0], "base64");
    return {
      state: buf[0],
      bps: buf.readUInt16LE(1),
      amount: buf.readBigUInt64LE(8),
      fee: buf.readBigUInt64LE(16),
      net: buf.readBigUInt64LE(24),
    };
  };

  let st = await readEscrow();
  if (st.state !== 1 || st.fee + st.net !== testAmount) {
    throw new Error("InitFund invariant failed: " + JSON.stringify(st, (_, v) => typeof v === "bigint" ? v.toString() : v));
  }

  // Fund tiny fee lamports to builder & arbiter? Better: payer pays tx fees, builder signs SubmitWork!
  const stepTx = async (signer, action, nowUtc) => {
    const ixData = Buffer.alloc(9);
    ixData[0] = action;
    ixData.writeBigUInt64LE(nowUtc, 1);
    const bh = (await rpc(rpcUrl, "getLatestBlockhash", [{ commitment: "confirmed" }])).value.blockhash;
    const keys = signer.pub58 === payer.pub58
      ? [payer, escrow, program]
      : [payer, signer, escrow, program];
    const wm = new Map([[payer.pub58, true], [signer.pub58, false], [escrow.pub58, true], [program.pub58, false]]);
    if (signer.pub58 === payer.pub58) wm.set(payer.pub58, true);
    const sm = new Map([[payer.pub58, true], [signer.pub58, true], [escrow.pub58, false], [program.pub58, false]]);
    const signers = signer.pub58 === payer.pub58 ? [payer] : [payer, signer];
    return sendLegacyTx(rpcUrl, payer, signers, bh, keys, wm, sm, [
      { programId: program.pub58, accounts: [escrow.pub58, signer.pub58], data: ixData },
    ]);
  };

  // Action 1: SubmitWork by builder before deadline -> state=2 (Submitted)
  const tx2 = await stepTx(builder, 1, 1750000000n);
  st = await readEscrow();
  if (st.state !== 2) throw new Error("Expected state=2 Submitted, got " + st.state);

  // Action 4: RaiseDispute by builder -> state=5 (Disputed)
  const tx3 = await stepTx(builder, 4, 1760000000n);
  st = await readEscrow();
  if (st.state !== 5) throw new Error("Expected state=5 Disputed, got " + st.state);

  // Action 5: ResolveDispute by distinct arbiter -> state=3 (Settled)
  const tx4 = await stepTx(arbiter, 5, 1770000000n);
  st = await readEscrow();
  if (st.state !== 3) throw new Error("Expected state=3 Settled, got " + st.state);

  // Negative test: replay ApproveSettle on Settled MUST fail on-chain!
  let replayRejected = false;
  try {
    await stepTx(payer, 2, 1780000000n);
  } catch {
    replayRejected = true;
  }
  if (!replayRejected) throw new Error("Replay transition was NOT rejected on-chain!");

  console.log(JSON.stringify({
    status: "PASS_ONCHAIN",
    rpc_url: rpcUrl,
    program_id: programIdStr,
    escrow_account: escrow.pub58,
    test_amount_u64: testAmount.toString(),
    fee_u64: st.fee.toString(),
    net_u64: st.net.toString(),
    exact_conservation: (st.fee + st.net === testAmount),
    final_state: st.state,
    replay_rejected_onchain: replayRejected,
    tx_signatures: {
      init_fund: tx1,
      submit_work: tx2,
      raise_dispute: tx3,
      resolve_dispute: tx4,
    },
  }, null, 2));
}

main().catch((e) => { console.error(e); process.exit(1); });

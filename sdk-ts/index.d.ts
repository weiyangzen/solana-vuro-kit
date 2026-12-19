export interface SolanaVuroSdk {
  readonly wasmBytes: number;
  computeFee(amount: bigint, bpsFee: bigint): bigint;
  computeNetPayout(amount: bigint, bpsFee: bigint): bigint;
  computeWireTag(discLo: number, discHi: number, amount: bigint, deadline: bigint, bpsFee: number): number;
  validateTransition(
    curState: number,
    action: number,
    sponsorSig: boolean,
    builderSig: boolean,
    arbiterSig: boolean,
    nowUtc: bigint,
    deadlineUtc: bigint,
    amount: bigint
  ): number;
}

export declare function loadSolanaVuroSdk(wasmUrl?: URL | string): Promise<SolanaVuroSdk>;

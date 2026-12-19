//! Zero-dependency `#![no_std]` Solana SBF On-Chain Escrow Program.
//! Implements the exact 6-state Bounty Escrow & overflow-safe `u64` BPS fee split
//! defined in `vuro/solana_escrow_math.vuro` (Open-Vuro v1.5.0).
//!
//! Zero external crates.io dependencies. Compiles directly to a tiny deployable SBF `.so`
//! via `cargo-build-sbf` (Agave platform-tools).
//!
//! Account layout (128 bytes, owned by this program):
//!   [0]      state: u8 (0=Uninit, 1=Funded, 2=Submitted, 3=Settled, 4=Cancelled, 5=Disputed)
//!   [1..3]   bps_fee: u16 LE (0..=10000)
//!   [3..8]   reserved
//!   [8..16]  amount: u64 LE
//!   [16..24] fee_u64: u64 LE
//!   [24..32] net_u64: u64 LE
//!   [32..40] deadline_utc: u64 LE
//!   [40..72] sponsor: [u8; 32]
//!   [72..104] builder: [u8; 32]
//!   [104..128] last_tag_hash_prefix / reserved
//!
//! Instruction data:
//!   [0] action: u8 (0=InitFund, 1=SubmitWork, 2=ApproveSettle, 3=CancelExpired, 4=RaiseDispute, 5=ResolveDispute)
//!   For action 0 (InitFund, 26 bytes): [0]=0, [1..9]=amount LE, [9..17]=deadline LE, [17..25]=now LE, [25..27]=bps LE
//!   For actions 1..=5 (9 bytes):       [0]=action, [1..9]=now LE

#![no_std]

#[cfg(target_os = "solana")]
#[panic_handler]
fn panic(_info: &core::panic::PanicInfo) -> ! {
    loop {}
}

#[inline]
fn log_msg(_msg: &str) {
    // Pure zero-syscall SBPF bytecode: zero external symbols, deterministic custom error codes 1001..=1008.
}

/// Exact overflow-safe u64 basis-point fee split (mirrors `vuro/solana_escrow_math.vuro`).
#[inline]
pub fn compute_fee_u64(amount: u64, bps_fee: u64) -> u64 {
    let q = amount / 10_000;
    let r = amount % 10_000;
    q * bps_fee + (r * bps_fee) / 10_000
}

#[inline]
pub fn compute_net_payout_u64(amount: u64, bps_fee: u64) -> u64 {
    amount - compute_fee_u64(amount, bps_fee)
}

/// Exact 6-state transition guard (mirrors `vuro/solana_escrow_math.vuro`).
pub fn validate_escrow_transition(
    cur_state: u32,
    action: u32,
    is_sponsor_signer: bool,
    is_builder_signer: bool,
    is_arbiter_signer: bool,
    now_utc: u64,
    deadline_utc: u64,
    amount: u64,
) -> Option<u8> {
    match action {
        0 => {
            if cur_state == 0 && is_sponsor_signer && amount > 0 && deadline_utc > now_utc {
                Some(1)
            } else {
                None
            }
        }
        1 => {
            if cur_state == 1 && is_builder_signer && now_utc <= deadline_utc {
                Some(2)
            } else {
                None
            }
        }
        2 => {
            if cur_state == 2 && is_sponsor_signer {
                Some(3)
            } else {
                None
            }
        }
        3 => {
            if cur_state == 1 && is_sponsor_signer && now_utc > deadline_utc {
                Some(4)
            } else {
                None
            }
        }
        4 => {
            if cur_state == 2 && (is_sponsor_signer || is_builder_signer) {
                Some(5)
            } else {
                None
            }
        }
        5 => {
            if cur_state == 5 && is_arbiter_signer {
                Some(3)
            } else {
                None
            }
        }
        _ => None,
    }
}

#[inline]
unsafe fn read_u64_le(p: *const u8) -> u64 {
    let mut b = [0u8; 8];
    core::ptr::copy_nonoverlapping(p, b.as_mut_ptr(), 8);
    u64::from_le_bytes(b)
}

#[inline]
unsafe fn write_u64_le(p: *mut u8, v: u64) {
    let b = v.to_le_bytes();
    core::ptr::copy_nonoverlapping(b.as_ptr(), p, 8);
}

#[inline]
unsafe fn read_u16_le(p: *const u8) -> u16 {
    let mut b = [0u8; 2];
    core::ptr::copy_nonoverlapping(p, b.as_mut_ptr(), 2);
    u16::from_le_bytes(b)
}

#[inline]
unsafe fn eq_32(a: *const u8, b: *const u8) -> bool {
    let mut diff: u8 = 0;
    let mut i = 0;
    while i < 32 {
        diff |= *a.add(i) ^ *b.add(i);
        i += 1;
    }
    diff == 0
}

const ERR_BAD_ACCOUNTS: u64 = 1001;
const ERR_BAD_OWNER: u64 = 1002;
const ERR_NOT_WRITABLE: u64 = 1003;
const ERR_DATA_TOO_SMALL: u64 = 1004;
const ERR_BAD_IX: u64 = 1005;
const ERR_BAD_BPS: u64 = 1006;
const ERR_INVALID_TRANSITION: u64 = 1007;
const ERR_SIGNER_MISMATCH: u64 = 1008;

/// Official Solana SBF runtime entrypoint (SVM serialized account buffer).
#[no_mangle]
pub unsafe extern "C" fn entrypoint(input: *mut u8) -> u64 {
    let mut off: usize = 0;
    let num_accounts = read_u64_le(input.add(off));
    off += 8;
    if num_accounts < 2 {
        log_msg("escrow_vuro: need >= 2 accounts (escrow, signer)");
        return ERR_BAD_ACCOUNTS;
    }

    // Account 0: escrow state account
    if *input.add(off) != 0xFF {
        return ERR_BAD_ACCOUNTS;
    }
    let esc_writable = *input.add(off + 2);
    let esc_owner = input.add(off + 40);
    let esc_data_len = read_u64_le(input.add(off + 80)) as usize;
    let esc_data = input.add(off + 88);
    if esc_writable == 0 {
        return ERR_NOT_WRITABLE;
    }
    if esc_data_len < 160 {
        return ERR_DATA_TOO_SMALL;
    }
    off += 88 + esc_data_len + 10_240;
    off = (off + 7) & !7;
    off += 8; // rent_epoch

    // Account 1: authority signer
    if *input.add(off) != 0xFF {
        return ERR_BAD_ACCOUNTS;
    }
    let auth_is_signer = *input.add(off + 1) != 0;
    let auth_key = input.add(off + 8);
    let auth_data_len = read_u64_le(input.add(off + 80)) as usize;
    off += 88 + auth_data_len + 10_240;
    off = (off + 7) & !7;
    off += 8;

    // Skip any remaining accounts (optional acc2 = builder, acc3 = arbiter on InitFund)
    let mut idx = 2u64;
    let mut acc2_key: *const u8 = core::ptr::null();
    let mut acc3_key: *const u8 = core::ptr::null();
    while idx < num_accounts {
        let dup = *input.add(off);
        if dup != 0xFF {
            off += 8;
        } else {
            if idx == 2 { acc2_key = input.add(off + 8); }
            if idx == 3 { acc3_key = input.add(off + 8); }
            let dl = read_u64_le(input.add(off + 80)) as usize;
            off += 88 + dl + 10_240;
            off = (off + 7) & !7;
            off += 8;
        }
        idx += 1;
    }

    let ix_len = read_u64_le(input.add(off)) as usize;
    off += 8;
    let ix_data = input.add(off);
    off += ix_len;
    let program_id = input.add(off);

    if !eq_32(esc_owner, program_id) {
        log_msg("escrow_vuro: escrow account not owned by program");
        return ERR_BAD_OWNER;
    }
    if ix_len < 9 {
        return ERR_BAD_IX;
    }

    let action = *ix_data as u32;
    let cur_state = *esc_data as u32;

    if action == 0 {
        if ix_len < 27 {
            return ERR_BAD_IX;
        }
        let amount = read_u64_le(ix_data.add(1));
        let deadline = read_u64_le(ix_data.add(9));
        let now_utc = read_u64_le(ix_data.add(17));
        let bps = read_u16_le(ix_data.add(25)) as u64;
        if bps > 10_000 {
            return ERR_BAD_BPS;
        }
        let next = match validate_escrow_transition(
            cur_state, 0, auth_is_signer, false, false, now_utc, deadline, amount,
        ) {
            Some(s) => s,
            None => return ERR_INVALID_TRANSITION,
        };
        let fee = compute_fee_u64(amount, bps);
        let net = compute_net_payout_u64(amount, bps);
        *esc_data = next;
        let bps_bytes = (bps as u16).to_le_bytes();
        *esc_data.add(1) = bps_bytes[0];
        *esc_data.add(2) = bps_bytes[1];
        write_u64_le(esc_data.add(8), amount);
        write_u64_le(esc_data.add(16), fee);
        write_u64_le(esc_data.add(24), net);
        write_u64_le(esc_data.add(32), deadline);
        core::ptr::copy_nonoverlapping(auth_key, esc_data.add(40), 32); // sponsor
        let bptr = if !acc2_key.is_null() { acc2_key } else { auth_key };
        let aptr = if !acc3_key.is_null() { acc3_key } else { auth_key };
        core::ptr::copy_nonoverlapping(bptr, esc_data.add(72), 32); // builder
        core::ptr::copy_nonoverlapping(aptr, esc_data.add(104), 32); // arbiter
        log_msg("escrow_vuro: InitFund OK (state=Funded, fee+net=amount exact)");
        0
    } else {
        let now_utc = read_u64_le(ix_data.add(1));
        let deadline = read_u64_le(esc_data.add(32));
        let amount = read_u64_le(esc_data.add(8));
        let is_sponsor = auth_is_signer && eq_32(auth_key, esc_data.add(40));
        let is_builder = auth_is_signer && eq_32(auth_key, esc_data.add(72));
        let is_arbiter = auth_is_signer && eq_32(auth_key, esc_data.add(104));
        if !auth_is_signer {
            return ERR_SIGNER_MISMATCH;
        }
        let next = match validate_escrow_transition(
            cur_state, action, is_sponsor, is_builder, is_arbiter, now_utc, deadline, amount,
        ) {
            Some(s) => s,
            None => return ERR_INVALID_TRANSITION,
        };
        *esc_data = next;
        log_msg("escrow_vuro: transition OK");
        0
    }
}

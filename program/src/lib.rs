//! Solana Anchor-Compatible Bounty Escrow Program, Borsh Codec & Vuro v1.5 Formal State Machine.
//! Dual-licensed MIT OR Apache-2.0. Zero external crates.io dependencies.

pub mod sha256;

extern "C" {
    fn vuro_sol_compute_fee(amount: u64, bps_fee: u64) -> u64;
    fn vuro_sol_compute_net(amount: u64, bps_fee: u64) -> u64;
    fn vuro_sol_wire_tag(dlo: u32, dhi: u32, alo: u32, ahi: u32, tlo: u32, thi: u32, bps: u32) -> u32;
    fn vuro_sol_transition(
        cur_state: u32, action: u32,
        sponsor_sig: u32, builder_sig: u32, arbiter_sig: u32,
        now_utc: u64, deadline_utc: u64, amount: u64,
    ) -> u32;
}

pub type Pubkey = [u8; 32];

pub fn anchor_discriminator(ix_name: &str) -> [u8; 8] {
    let dig = sha256::sha256_bytes(&[b"global:", ix_name.as_bytes()]);
    let mut out = [0u8; 8];
    out.copy_from_slice(&dig[..8]);
    out
}

/// Deterministic Solana PDA hash: SHA-256(seeds || bump || program_id || "ProgramDerivedAddress").
pub fn derive_escrow_pda(program_id: &Pubkey, sponsor: &Pubkey, bounty_id: u64, bump: u8) -> Pubkey {
    let bid = bounty_id.to_le_bytes();
    let b = [bump];
    sha256::sha256_bytes(&[b"escrow_v1", sponsor, &bid, &b, program_id, b"ProgramDerivedAddress"])
}

#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EscrowState {
    Uninit = 0,
    Funded = 1,
    Submitted = 2,
    Settled = 3,
    Cancelled = 4,
    Disputed = 5,
}

impl EscrowState {
    fn from_u32(v: u32) -> Option<Self> {
        match v {
            0 => Some(Self::Uninit),
            1 => Some(Self::Funded),
            2 => Some(Self::Submitted),
            3 => Some(Self::Settled),
            4 => Some(Self::Cancelled),
            5 => Some(Self::Disputed),
            _ => None,
        }
    }
}

#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EscrowAction {
    InitFund = 0,
    SubmitWork = 1,
    ApproveSettle = 2,
    CancelExpired = 3,
    RaiseDispute = 4,
    ResolveDispute = 5,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EscrowAccount {
    pub program_id: Pubkey,
    pub pda: Pubkey,
    pub bump: u8,
    pub bounty_id: u64,
    pub sponsor: Pubkey,
    pub builder: Pubkey,
    pub arbiter: Pubkey,
    pub mint_usdc: Pubkey,
    pub amount_usdc_micro: u64,
    pub bps_fee: u32,
    pub deadline_utc_s: u64,
    pub submission_hash: [u8; 32],
    pub state: EscrowState,
    pub settled_builder_amount: u64,
    pub settled_fee_amount: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SignerContext {
    pub signer: Pubkey,
    pub owner_program: Pubkey,
    pub is_writable: bool,
    pub now_utc_s: u64,
}

impl EscrowAccount {
    pub fn init_fund(
        program_id: Pubkey,
        bounty_id: u64,
        bump: u8,
        sponsor: Pubkey,
        builder: Pubkey,
        arbiter: Pubkey,
        mint_usdc: Pubkey,
        amount_usdc_micro: u64,
        bps_fee: u32,
        deadline_utc_s: u64,
        ctx: SignerContext,
    ) -> Result<Self, &'static str> {
        if !ctx.is_writable { return Err("ERR_ACCOUNT_NOT_WRITABLE"); }
        if ctx.owner_program != program_id { return Err("ERR_INVALID_OWNER_PROGRAM"); }
        if bps_fee > 10_000 { return Err("ERR_BPS_FEE_EXCEEDS_10000"); }
        if sponsor == [0u8; 32] || builder == [0u8; 32] || mint_usdc == [0u8; 32] {
            return Err("ERR_ZERO_PUBKEY");
        }
        let is_sp = u32::from(ctx.signer == sponsor);
        let next = unsafe {
            vuro_sol_transition(
                EscrowState::Uninit as u32,
                EscrowAction::InitFund as u32,
                is_sp, 0, 0,
                ctx.now_utc_s, deadline_utc_s, amount_usdc_micro,
            )
        };
        let state = EscrowState::from_u32(next).ok_or("ERR_TRANSITION_REJECTED_INIT")?;
        let pda = derive_escrow_pda(&program_id, &sponsor, bounty_id, bump);
        Ok(Self {
            program_id, pda, bump, bounty_id, sponsor, builder, arbiter, mint_usdc,
            amount_usdc_micro, bps_fee, deadline_utc_s,
            submission_hash: [0u8; 32],
            state,
            settled_builder_amount: 0,
            settled_fee_amount: 0,
        })
    }

    pub fn apply_action(&mut self, action: EscrowAction, ctx: SignerContext, work_hash: Option<[u8; 32]>) -> Result<(), &'static str> {
        if !ctx.is_writable { return Err("ERR_ACCOUNT_NOT_WRITABLE"); }
        if ctx.owner_program != self.program_id { return Err("ERR_INVALID_OWNER_PROGRAM"); }
        if derive_escrow_pda(&self.program_id, &self.sponsor, self.bounty_id, self.bump) != self.pda {
            return Err("ERR_PDA_SUBSTITUTION_ATTACK");
        }
        let is_sp = u32::from(ctx.signer == self.sponsor);
        let is_bu = u32::from(ctx.signer == self.builder);
        let is_ar = u32::from(ctx.signer == self.arbiter);
        let next = unsafe {
            vuro_sol_transition(
                self.state as u32,
                action as u32,
                is_sp, is_bu, is_ar,
                ctx.now_utc_s, self.deadline_utc_s, self.amount_usdc_micro,
            )
        };
        let new_state = EscrowState::from_u32(next).ok_or("ERR_TRANSITION_REJECTED")?;
        if action == EscrowAction::SubmitWork {
            let h = work_hash.ok_or("ERR_MISSING_SUBMISSION_HASH")?;
            if h == [0u8; 32] { return Err("ERR_ZERO_SUBMISSION_HASH"); }
            self.submission_hash = h;
        }
        if new_state == EscrowState::Settled {
            let (fee, net) = compute_payout_split(self.amount_usdc_micro, self.bps_fee)?;
            assert_eq!(fee.checked_add(net), Some(self.amount_usdc_micro));
            self.settled_fee_amount = fee;
            self.settled_builder_amount = net;
        }
        self.state = new_state;
        Ok(())
    }
}

pub fn compute_payout_split(amount_usdc_micro: u64, bps_fee: u32) -> Result<(u64, u64), &'static str> {
    if bps_fee > 10_000 { return Err("ERR_BPS_FEE_EXCEEDS_10000"); }
    let fee = unsafe { vuro_sol_compute_fee(amount_usdc_micro, bps_fee as u64) };
    let net = unsafe { vuro_sol_compute_net(amount_usdc_micro, bps_fee as u64) };
    Ok((fee, net))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InitEscrowIx {
    pub sponsor: Pubkey,
    pub mint: Pubkey,
    pub amount_usdc_micro: u64,
    pub deadline_utc_s: u64,
    pub bps_fee: u32,
}

impl InitEscrowIx {
    pub const WIRE_LEN: usize = 96;

    pub fn encode_borsh(&self) -> Result<([u8; Self::WIRE_LEN], u32), &'static str> {
        if self.bps_fee > 10_000 { return Err("ERR_BPS_FEE_EXCEEDS_10000"); }
        if self.amount_usdc_micro == 0 { return Err("ERR_ZERO_AMOUNT"); }
        let disc = anchor_discriminator("init_escrow");
        let dlo = u32::from_le_bytes(disc[0..4].try_into().unwrap());
        let dhi = u32::from_le_bytes(disc[4..8].try_into().unwrap());
        let tag = unsafe {
            vuro_sol_wire_tag(
                dlo, dhi,
                self.amount_usdc_micro as u32, (self.amount_usdc_micro >> 32) as u32,
                self.deadline_utc_s as u32, (self.deadline_utc_s >> 32) as u32,
                self.bps_fee,
            )
        };
        let mut buf = [0u8; Self::WIRE_LEN];
        buf[0..8].copy_from_slice(&disc);
        buf[8..40].copy_from_slice(&self.sponsor);
        buf[40..72].copy_from_slice(&self.mint);
        buf[72..80].copy_from_slice(&self.amount_usdc_micro.to_le_bytes());
        buf[80..88].copy_from_slice(&self.deadline_utc_s.to_le_bytes());
        buf[88..92].copy_from_slice(&self.bps_fee.to_le_bytes());
        buf[92..96].copy_from_slice(&tag.to_le_bytes());
        Ok((buf, tag))
    }

    pub fn decode_borsh(raw: &[u8]) -> Result<(Self, u32), &'static str> {
        if raw.len() != Self::WIRE_LEN { return Err("ERR_BAD_WIRE_LEN"); }
        let disc = anchor_discriminator("init_escrow");
        if raw[0..8] != disc { return Err("ERR_BAD_DISCRIMINATOR"); }
        let mut sponsor = [0u8; 32];
        let mut mint = [0u8; 32];
        sponsor.copy_from_slice(&raw[8..40]);
        mint.copy_from_slice(&raw[40..72]);
        let amount_usdc_micro = u64::from_le_bytes(raw[72..80].try_into().unwrap());
        let deadline_utc_s = u64::from_le_bytes(raw[80..88].try_into().unwrap());
        let bps_fee = u32::from_le_bytes(raw[88..92].try_into().unwrap());
        let got_tag = u32::from_le_bytes(raw[92..96].try_into().unwrap());
        if bps_fee > 10_000 || amount_usdc_micro == 0 { return Err("ERR_INVALID_FIELDS"); }
        let dlo = u32::from_le_bytes(disc[0..4].try_into().unwrap());
        let dhi = u32::from_le_bytes(disc[4..8].try_into().unwrap());
        let exp_tag = unsafe {
            vuro_sol_wire_tag(
                dlo, dhi,
                amount_usdc_micro as u32, (amount_usdc_micro >> 32) as u32,
                deadline_utc_s as u32, (deadline_utc_s >> 32) as u32,
                bps_fee,
            )
        };
        if got_tag != exp_tag { return Err("ERR_WIRE_TAG_MISMATCH"); }
        Ok((Self { sponsor, mint, amount_usdc_micro, deadline_utc_s, bps_fee }, got_tag))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_escrow_lifecycle_and_security_invariants() {
        let prog = [0xAA; 32];
        let sponsor = [0x11; 32];
        let builder = [0x22; 32];
        let arbiter = [0x33; 32];
        let attacker = [0x99; 32];
        let usdc = [0x44; 32];
        let t0 = 1_800_000_000u64;
        let dl = t0 + 86_400;

        // Non-sponsor cannot init
        assert!(EscrowAccount::init_fund(
            prog, 1, 255, sponsor, builder, arbiter, usdc, 2_500_000_000, 250, dl,
            SignerContext { signer: attacker, owner_program: prog, is_writable: true, now_utc_s: t0 }
        ).is_err());

        // Read-only account rejected
        assert!(EscrowAccount::init_fund(
            prog, 1, 255, sponsor, builder, arbiter, usdc, 2_500_000_000, 250, dl,
            SignerContext { signer: sponsor, owner_program: prog, is_writable: false, now_utc_s: t0 }
        ).is_err());

        let mut acc = EscrowAccount::init_fund(
            prog, 1, 255, sponsor, builder, arbiter, usdc, 2_500_000_000, 250, dl,
            SignerContext { signer: sponsor, owner_program: prog, is_writable: true, now_utc_s: t0 }
        ).unwrap();
        assert_eq!(acc.state, EscrowState::Funded);

        // Sponsor cannot cancel before deadline!
        assert!(acc.apply_action(
            EscrowAction::CancelExpired,
            SignerContext { signer: sponsor, owner_program: prog, is_writable: true, now_utc_s: dl },
            None
        ).is_err());

        // Attacker cannot submit work
        assert!(acc.apply_action(
            EscrowAction::SubmitWork,
            SignerContext { signer: attacker, owner_program: prog, is_writable: true, now_utc_s: t0 + 10 },
            Some([0x55; 32])
        ).is_err());

        // Builder submits work before deadline
        acc.apply_action(
            EscrowAction::SubmitWork,
            SignerContext { signer: builder, owner_program: prog, is_writable: true, now_utc_s: t0 + 100 },
            Some([0x55; 32])
        ).unwrap();
        assert_eq!(acc.state, EscrowState::Submitted);

        // Builder cannot self-approve settlement!
        assert!(acc.apply_action(
            EscrowAction::ApproveSettle,
            SignerContext { signer: builder, owner_program: prog, is_writable: true, now_utc_s: t0 + 200 },
            None
        ).is_err());

        // Sponsor approves -> exact 2.5% fee split (62,500,000 fee + 2,437,500,000 net)
        acc.apply_action(
            EscrowAction::ApproveSettle,
            SignerContext { signer: sponsor, owner_program: prog, is_writable: true, now_utc_s: t0 + 200 },
            None
        ).unwrap();
        assert_eq!(acc.state, EscrowState::Settled);
        assert_eq!(acc.settled_fee_amount, 62_500_000);
        assert_eq!(acc.settled_builder_amount, 2_437_500_000);

        // Double-settle replay MUST fail!
        assert!(acc.apply_action(
            EscrowAction::ApproveSettle,
            SignerContext { signer: sponsor, owner_program: prog, is_writable: true, now_utc_s: t0 + 300 },
            None
        ).is_err());
    }

    #[test]
    fn u64_max_fee_split_exact_conservation() {
        for bps in [0u32, 1, 50, 250, 5000, 9999, 10000] {
            let (fee, net) = compute_payout_split(u64::MAX, bps).unwrap();
            assert_eq!(fee.checked_add(net), Some(u64::MAX));
        }
    }
}

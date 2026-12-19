#include "../../vuro/generated/solana_escrow_math.c"

uint64_t vuro_sol_compute_fee(uint64_t amount, uint64_t bps_fee) {
    return vf_compute_fee_u64(amount, bps_fee);
}

uint64_t vuro_sol_compute_net(uint64_t amount, uint64_t bps_fee) {
    return vf_compute_net_payout_u64(amount, bps_fee);
}

uint32_t vuro_sol_wire_tag(
    uint32_t dlo, uint32_t dhi,
    uint32_t alo, uint32_t ahi,
    uint32_t tlo, uint32_t thi,
    uint32_t bps
) {
    return vf_compute_wire_tag(dlo, dhi, alo, ahi, tlo, thi, bps);
}

uint32_t vuro_sol_transition(
    uint32_t cur_state,
    uint32_t action,
    uint32_t sponsor_sig,
    uint32_t builder_sig,
    uint32_t arbiter_sig,
    uint64_t now_utc,
    uint64_t deadline_utc,
    uint64_t amount
) {
    return vf_validate_escrow_transition(
        cur_state, action, sponsor_sig, builder_sig, arbiter_sig, now_utc, deadline_utc, amount
    );
}

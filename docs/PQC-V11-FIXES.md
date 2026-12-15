# PQC 11.3 v1.1: fixes after the follow-up reviews of 2026-12-14

Branch `pqc-on-125-v11`, from `pqc-gaps` (which is `2c2e71d` plus the N1/N2/N3 work). The
reviewed heads `pqc-on-125` 2c2e71d, `pqc-lab` 931ffa9, `pqc-rehearsal-rollback-125` 574b3ae and
`pqc-wallet` 67542a0 are unchanged. The fee per byte stays at the full tariff (decision 11.5).

| Finding | Change | Test |
|---|---|---|
| PQC-V11-02 / M01 (partial) | `set_recovery_allowed(false)` cancels a pending request through `cancel_pending`, so the 7-day cooldown of §4 also starts here. Weight: one more write, base time raised from 35.2 to 40 µs until it is measured again. The doc comment no longer names governance signers (§14: they keep recovery on). | `v11_02_switching_recovery_off_starts_the_cooldown`: no cooldown without a request; with one, the stored block is now + cooldown, a request one block earlier is refused (in the pool and as a call) and at the boundary it works. Fails on the old code. |
| PQC-V11-05 | `CheckPqcSignature::validate` first clears a `PendingPqcVerification` left in the same overlay; `VerifyPqcSignature` takes the record before the payment check, still verifying after it. Extension weight: one more read. `try_state` also checks `RecoveryDisabled ⊆ PqcKeys` and `NextUnbindRequest ⊆ PqcKeys`. | `v11_05_a_leftover_check_does_not_reach_the_next_transaction`; runtime test N2 through `Executive` now shows a leftover record being cleared and the next legacy transaction applied. Both fail on the old code. |
| Gap 17 | The rehearsal checks that the rollback runtime's transaction version is above the PQC runtime's, and equals `ROLLBACK_TX` (3). | Rehearsal check. |

The rollback runtime 127 (`574b3ae`) is unaffected: storage items and the pallet index are unchanged.

Wallet findings PQC-V11-01, -03 and -04 are fixed in `mfcoin-wallet`, not in the runtime.
Measurements on the candidate (all in `PQC-126-READINESS.md`): rehearsal 46 of 46; `set_recovery_allowed`
on Node 1 39.71 µs against 40 µs in code; §8 block fill 1,000 hybrid transactions per block, now by weight; the
single-block limit of the 127 cleanup (M03).

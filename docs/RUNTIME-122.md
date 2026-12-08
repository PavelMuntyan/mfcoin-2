# Runtime 122

Runtime 122 is the on-chain runtime 117 plus four changes to `pallet-mfc-rewards`. Nothing else
from runtime 120, Runtime 121 or the SDK 50 upgrade is included.

| | |
| --- | --- |
| On-chain 117 | Blake2-256 `0xb7f166eb…19378bf`, 548,538 bytes: artifact of mf-life run 45493192039, built from `7cf7e48a30eb084c14e51325839e3ea5bfc8f0c1` |
| Base source | `2606af8d6ec2f927c3ad60a3e9ca0cf65d615485`; its `runtime/` and `pallets/` are identical to `7cf7e48`, only Cargo gained one node-only dependency |
| Toolchain | Rust 1.88.0, `cargo +1.88.0 build --locked --release` on `ubuntu-latest` in `/home/runner/work/mf-life/mf-life` (the WASM embeds absolute source paths) |
| Build | `.github/workflows/build-runtime-122.yml` rebuilds 117 from `7cf7e48` and requires the on-chain hash before trusting the candidate |
| Node | Unchanged. The workflow checks that 122 imports no host function that 117 does not already use, so the deployed node binary executes it |

## Changes

1. **Descendant GRANDPA evidence.** `release_validator_reward` accepts a justification whose
   commit target is the mature target or a later block, provided the commit target hash is the
   canonical hash at that height. GRANDPA finalizes several blocks per round and stores a
   justification only for the last one, so under 117 about 30 % of validator obligations could
   never be released and expired.
2. **Fee-free successful releases.** A successful release returns `Pays::No`. Each mature target
   can be released only once and only with valid GRANDPA evidence; failed calls still pay.
3. **Validator compensation.** The governance account can start (`start_validator_compensation`)
   and stop (`stop_validator_compensation`) ten tranches of 5,926.693302882628 MFC, one every
   100,800 blocks, to the rewards treasury. The total is capped at 59,266.933028826280 MFC and can
   never exceed the recorded legacy debt.
4. **Debt migration (`MigrateToV1`).** On upgrade, `LegacyValidatorUnissuedTotal` is set once to
   `accrued − paid − credit − still-releasable obligations`. Obligations that expire after the
   upgrade are counted in `ValidatorExpiredTotal` instead.

`RewardTotals` keeps its SCALE layout; the new totals are exposed through the additional runtime
API methods `reward_expiration_totals` and `validator_compensation_status`.

`BlockHashCount` (2,400) and `EvidenceRetention` (1,200) stay as in 117.

## Relayer

`node/examples/reward_relayer.rs` uses the nearest justified finalized descendant for a target
that has no justification of its own, but only once the chain reports `specVersion >= 122`. If no
descendant is justified yet it waits rather than skipping the target; a target is skipped only
when its obligation has expired. Before the upgrade it behaves exactly as the deployed relayer
(local `sdk-upgrade` commit 803f25f, with RPC failover and nonce-race retries), ported to the
subxt version of this workspace.

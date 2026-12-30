# Post-quantum cryptography roadmap

Status, 2026-12-30: a design track with a tested prototype. Not active on any public MFCoin network, Testnet or Main Net. No activation date is set. Current Sr25519 accounts and Ed25519 GRANDPA authorities remain the cryptography in use. Progress by stage: https://mf.life/roadmap/ (item 11). Explanation for users: https://mf.life/pqc/.

## Goals and boundaries

The first post-quantum project concerns user-account signatures. It does not replace GRANDPA, change genesis or require a new chain. The goals are to preserve existing account addresses where possible, make migration optional and avoid a flag day for wallets, Explorer and pending transactions.

The immediate threats are future signature forgery and the operational cost of migrating a live network. AES-256-GCM in the wallet vault does not need an emergency replacement. TLS/post-quantum key exchange is a separate infrastructure topic and must not be confused with transaction signatures.

## Candidate primitives

ML-DSA-65 is chosen for user transactions; the [decision record](PQC-DECISION-11.2.md) was accepted on 2026-12-16. SLH-DSA is still only a candidate for infrequent cold governance signatures. Nothing is a protocol constant of a public network until a runtime with it is enacted.

| Primitive | Public key | Signature | Intended evaluation |
| --- | ---: | ---: | --- |
| Current Sr25519 | 32 bytes | 64 bytes | Existing accounts |
| ML-DSA-65 | 1952 bytes | 3309 bytes | User transactions |
| SLH-DSA | Parameter-dependent | Much larger than ML-DSA | Cold governance evaluation |

Production selection requires maintained libraries, reproducible builds, published test vectors, side-channel review, safe randomness and secret-memory handling, fuzzing and an independent security review. Do not implement the primitives or a seed-derivation standard in-house.

## Account and address design

Keep the existing 32-byte account identifier and Bech32m address representation. A new PQC-only account identifier can be derived with a versioned, domain-separated hash of its PQC public key. An existing account can retain its current account ID by binding a PQC key through a transaction signed by its current Sr25519 key.

Store the PQC public key on chain once when the binding is revealed. Later extrinsics reference the account ID instead of repeatedly paying for the full public key. Every signing payload must remain bound to the chain genesis, nonce, mortality and call data. Key rotation, algorithm versioning and the legacy and hybrid account states are specified in [PQC-SPEC-11.3.md](PQC-SPEC-11.3.md); the PQC-only state is reserved and not part of the first version.

A twelve-word Sr25519 seed must not silently be described as a PQC backup. Any PQC derivation needs a separately reviewed, domain-separated standard and an explicit user backup flow.

## Hybrid migration

The first Testnet migration should require both the current Sr25519 signature and the bound PQC signature for migrated accounts. This tests the transition without immediately removing the existing verification path. PQC-only accounts can follow after hybrid behavior, recovery and tooling are proven.

Migration must cover:

- versioned signature and public-key encoding in runtime and Polkadot API metadata;
- account binding, rotation and watch-only behavior;
- wallet creation, import, backup, export and QR flows;
- multisig and governance signer migration;
- fee previews, runtime weights and full-block behavior with larger signatures;
- pending-transaction reconciliation, mortality and duplicate-submission protection;
- Explorer decoding, history, public API schemas and SDK compatibility;
- rollback without invalidating already finalized history. Before key binding opens, a rollback may return to a runtime without PQC. After that, a rollback must keep the bound keys.

Loss of an old key is not a reason for a privileged recovery path. Governance must not gain the ability to reassign arbitrary user accounts. The only recovery of a lost PQC key belongs to the account: a request signed with its Sr25519 key, a wait of at least 30 days during which the owner can cancel, then removal of the key. The owner can switch this path off.

Decided on 2026-12-28 for the runtime that opens binding, not reviewed yet: if a flaw is found in the PQC check, governance may pause the transactions of accounts with a PQC key for up to 7 days at a time and no more than twice in a row, then at least 7 days pass without a pause. Accounts without a PQC key are not paused. A pause can make the recovery wait longer; the planned limit is about 114 days in all.

## Phases and exit criteria

### 0. Architecture record

Document the candidate primitives, account states, address derivation, migration and compatibility requirements. Make no change to launch genesis or production signatures.

### Release discipline (prerequisite)

Every node release and runtime change follows [RELEASE-PROCESS.md](RELEASE-PROCESS.md): a committed release manifest, a node preflight that refuses mismatched builds, a public Testnet gate and a rehearsed rollback. The process and the current Main Net manifest have been in place since 2026-12-07; preflight is active on all four project validators.

### 1. Isolated laboratory

State: done. Results are in [PQC-LAB.md](PQC-LAB.md), the choice in [PQC-DECISION-11.2.md](PQC-DECISION-11.2.md).

Compare maintained implementations and produce deterministic test vectors, reproducible builds and memory/CPU measurements. Benchmark key generation, signing and verification on supported desktop, Android and runtime/WASM targets. Fuzz malformed keys, signatures and encoded extrinsics.

Exit when the implementation and parameter choices pass cryptographic and operational review.

### 2. PQC devnet

State: in progress. The prototype, upgrade, rollback and halt recovery are rehearsed on development networks. The current candidate is in review.

Implement versioned account binding and hybrid verification on an isolated network. Measure verification weight, block utilization, bandwidth, archive growth and fees with empty, typical and full blocks. Exercise reorgs, finality stalls, runtime rollback and expired transactions.

Exit when reproducible results are published and no unresolved consensus, finality or duplicate-signing issue remains.

### 3. Public Testnet migration

State: not started. It has two steps. Step 1 is the first PQC runtime with key binding closed; binding is never opened on that runtime. Step 2 opens binding with a later runtime, after another review.

In step 2, enable hybrid accounts on Testnet with real Chrome and Android flows, Explorer, SDK examples and recovery drills. Run the complete wallet matrix: create, bind, receive, sign, pending, finalize, rotate and watch-only. Testnet 2 runs with open binding for at least 45 days before binding can open on Main Net. An independent security audit is finished and its findings are resolved before binding opens on Main Net; it is not a condition of step 1, when no key can exist yet.

### 4. Optional Main Net activation

Activate only through the reviewed governance process after the Testnet evidence is accepted, in the same two steps: the new transaction format with binding closed, then binding. Existing Sr25519 accounts remain valid; migration is opt-in. Publish the runtime artifact, test vectors, weight changes and user migration guide before the proposal.

### 5. Separate consensus research

Evaluate post-quantum GRANDPA authorities, vote size, evidence verification and finality recovery independently of account migration. This phase requires upstream-compatible production evidence and must not be implied by hybrid account support.

## Public communication rules

Do not claim that MFCoin is quantum-resistant. ML-DSA-65 may be described as chosen for user signatures, not as deployed. Describe SLH-DSA as a candidate. Distinguish hybrid account signatures from post-quantum consensus, and never present a roadmap phase as deployed functionality.

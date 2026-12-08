# Reproducible build verification

## Build the runtime

Use Rust 1.88.0 with the `wasm32-unknown-unknown` target, LLVM/libclang and `protoc`. Node-based verification scripts require `@polkadot/api` 16.4.4; install it locally without changing the repository manifest with `npm install --no-save --package-lock=false @polkadot/api@16.4.4`.

The WASM embeds absolute source paths, so the hash below is reproduced only in the directory used by the original build, `/home/runner/work/mf-life/mf-life` on a GitHub-hosted `ubuntu-latest` runner:

```sh
git clone https://github.com/PavelMuntyan/mfcoin-2.git /home/runner/work/mf-life/mf-life
cd /home/runner/work/mf-life/mf-life
git checkout 7cf7e48a30eb084c14e51325839e3ea5bfc8f0c1
cargo +1.88.0 build --locked --release
```

Commit `211630e` (issuer binding) was never enacted: on-chain runtime 117 has no `SubjectIssuers` storage. `2606af8` has the same `runtime/` and `pallets/` sources as `7cf7e48`.

The runtime artifact is:

```text
target/release/wbuild/solochain-template-runtime/solochain_template_runtime.compact.compressed.wasm
```

The reviewed runtime-117 artifact contains 548,538 bytes and has this Blake2-256 hash:

```text
0xb7f166eb61484bc13749ce4ee03046eb9be2185b9c8c8eafd45367dd319378bf
```

The public CI artifact is stored as `runtime-117` in workflow run `45493192039` of the deployment repository. Its `mfcoin-source-sha` file must contain the commit shown above.

## Verify the scheduled proposal

`scripts/upgrade-runtime.mjs` checks the expected genesis, derives the governance multisig address from the configured signers and compares the local WASM Blake2-256 hash with the on-chain `SetCode` proposal before signing anything.

The deployment workflow's `verify_only` mode stops after these checks and submits no transaction. Execution uses the same artifact and proposal ID only after the scheduled finalized block.

## Runtime-119 proposal provenance

The Main Net proposal `0xda7e8503622d306ffd41ced4eebf9db0ef4e5813c8733bf92af1ac3c1f93e38e` is scheduled for block 52731 and contains code with Blake2-256 hash `0xcc0e5d10c2e6c1c1ce4e5a4f89408ab2c96932d97b5c19ccd96ddeb4ea5b7e38`. Runtime/pallet source is identical between `d2fc04665e5140527b2128214c196c698a591d82` and `8267a6415e9f09125ad679f0c6e0f13e059b8ad4`; the latter changes only the upgrade delay in the operator script.

A local compressed rebuild did not reproduce that hash. Do not describe it as a matching artifact. The exact on-chain code was instead extracted into an isolated genesis chain and executed directly: it reported runtime 119, stored project metadata and passed a real `burnOwned` balance/supply check. See `AUDIT.md` for the evidence and the remaining reproducibility limitation.

## Main Net node binary

The Main Net node binary `solochain-template-node` (85,397,288 bytes, SHA-256
`a5f92698f29ac3cb85a39b49421e4521d4ea2186862bf23e1b2d523b6f02c9b4`) was built on 2026-12-01 on
Node 2 (Ubuntu 22.04, GCC 11.4.0) and is the binary every Main Net validator runs. On 2026-12-08
it was rebuilt from scratch on the same host, in a private mount namespace with a fresh `target`,
and the result was byte-identical. Recipe:

- source: commit `fe62999030d7a2316e1bbd1b63d524fa2955ba4e`, checked out without `.git` (the
  binary reports version `0.1.0-unknown`); all 108 files of the original tree match this commit;
- directory: `/opt/mfcoin-mainnet-1c602` (absolute paths are embedded);
- toolchain: rustup `1.88.0-x86_64-unknown-linux-gnu` with `rust-src`, as root
  (`/root/.rustup`, `/root/.cargo/registry`), no `RUSTFLAGS`;
- `SKIP_WASM_BUILD=1`: the binary embeds no runtime WASM, it runs the on-chain runtime. Without
  this flag the binary is about 610 KB larger and differs.

```sh
SKIP_WASM_BUILD=1 cargo +1.88.0 build --locked --release -p solochain-template-node
sha256sum target/release/solochain-template-node
```

The `Reproduce node binary` workflow applies the same recipe in a clean container. CI does **not** yet
reproduce `a5f92698`, so the Node 2 rebuild is the current evidence. A matching CI run would also prove
that the result does not depend on that host. What is known, 2026-12-08:

- CI is deterministic on its own: every run gives `0780fa23…` for `-p solochain-template-node`, with
  `-j 4` and with `-j 16` (runs 48117186225 and 48174024405). Parallelism is not the cause.
- Node 2 is not fully stable either: of three clean rebuilds there, the first gave `6ab470b3…`, the
  next two gave `a5f92698`.
- The binaries differ only in one ThinLTO module of `toml_edit`: 22 strings, all `.llvm.<hash>` suffixes
  of promoted symbols and the order of a few constants. The `toml_edit` rlibs themselves are identical,
  so the difference appears in the final link.
- 126 of 937 rlibs differ between CI and Node 2, but not in ways that reach the binary:
  `macro_magic_core` embeds `const_random!(u32)`, a new random value on every compilation, even on
  Node 2; jemalloc's generated `private_namespace.h` changes its debug macro hashes.
- Remaining difference between the hosts: Intel i9-13900K (Node 2) against AMD EPYC (CI runners).

## Verify Main Net genesis without starting a node

Export the raw specification with the public candidate configuration:

```sh
export MFCOIN_PRODUCTION_CONFIG="$PWD/production.mainnet.json"
./target/release/solochain-template-node export-chain-spec --raw --chain production > chain-spec-raw.json
```

Run `scripts/verify-mainnet-genesis.mjs` with `MFC_MAINNET_RAW_SPEC` pointing to that file. The check requires:

- network ID `mfcoin2-mainnet` and runtime `specVersion=117`;
- the exact four configured GRANDPA authority IDs in order, each with weight 1;
- the governance account derived from the configured 2-of-3 signatories;
- the configured rewards treasury and activation block;
- no sudo key or Aura authorities;
- total issuance of exactly `1000000000000` base units (1 MFC);
- exactly one funded account, the configured treasury;
- zero funded balances for every other account and zero reserved/frozen balances for every account.

Compare the raw-spec SHA-256 across every production host before launch. After validator 1 starts, pin and compare the resulting genesis hash everywhere else.

## Regression checks

```sh
cargo +1.88.0 test --workspace
node scripts/check-production.mjs
node scripts/check-production-rewards.mjs
cd packages/address && npm test
```

Some integration checks build and start isolated local nodes with public development keys. They must never be pointed at production secrets or real user data.

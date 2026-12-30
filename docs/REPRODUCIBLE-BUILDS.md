# Reproducible build verification

## Build the runtime

Use Rust 1.88.0 with the `wasm32-unknown-unknown` target, LLVM/libclang and `protoc`. Node-based verification scripts require `@polkadot/api` 16.4.4; install it locally without changing the repository manifest with `npm install --no-save --package-lock=false @polkadot/api@16.4.4`.

The WASM embeds absolute paths, so the hash below is reproduced only with the layout of the original build on a GitHub-hosted `ubuntu-latest` runner. The source path alone is not enough: the WASM also carries paths into the cargo registry and the toolchain (runtime 126 has 172 strings under `/home/runner/.cargo/registry/` and 131 under `/home/runner/.rustup/toolchains/`). Set all three, as the second PQC reviewer found when reproducing runtimes 125 and 126 on their own server on 2026-12-16 (with `CARGO_HOME` and `RUSTUP_HOME` in another home directory the hash differed):

```sh
export CARGO_HOME=/home/runner/.cargo RUSTUP_HOME=/home/runner/.rustup
rustup toolchain install 1.88.0 --profile minimal --component rustfmt,clippy,rust-src --target wasm32-unknown-unknown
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

This section describes node 0.1.0. Main Net needs [node 0.2.2](#main-net-node-022) from block 632,700.

The Main Net node binary `solochain-template-node` (85,397,288 bytes, SHA-256
`a5f92698f29ac3cb85a39b49421e4521d4ea2186862bf23e1b2d523b6f02c9b4`) was built on 2026-12-01 on
Node 2 (Ubuntu 22.04, GCC 11.4.0) and is the binary Main Net started with. On 2026-12-08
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

The `Reproduce node binary` workflow applies the same recipe in a clean Ubuntu 22.04 container. On 2026-12-09 it
reproduced `a5f92698` byte for byte (run 48230959799, AMD EPYC runner), so the result does not depend on Node 2.

Two conditions that are easy to miss:

- **git must be installed**, and the build directory must not be inside a git repository. The build script of
  `wasmtime-internal-cache` 35.0.0 runs `git rev-parse HEAD` in its registry directory and embeds the output as
  `GIT_REV`. With git present outside a repository the value is empty, as on Node 2. Without git it falls back to
  `35.0.0`. That changes one code-generation unit of the crate, and through it the `.llvm.<hash>` suffixes of
  promoted symbols in the binary. This was the only difference between the earlier CI builds (`0780fa23…`) and the
  release.
- **Build the package, not the workspace**: `-p solochain-template-node`. A workspace build unifies features across
  all members and gives a different binary (`539e9835…` in the same run).

Other differences that do not reach the binary: 125 of 937 rlibs still differ between hosts. For example,
`macro_magic_core` embeds a new random `const_random!(u32)` on every compilation, and jemalloc's generated
`private_namespace.h` changes its debug macro hashes. One of three clean rebuilds on Node 2 gave `6ab470b3…`; its
cause is not known.

## Main Net node 0.2.2

Every Main Net node must run 0.2.2 before block 632,700 (expected around January 11, 2027); see the
[notice](https://mf.life/alerts/#mainnet-asert-2026-12-26). The binary is in the
[node-0.2.2 release](https://github.com/PavelMuntyan/mfcoin-2/releases/tag/node-0.2.2): 85,592,232 bytes, SHA-256
`bb47688a001951bdabcf8711a430c2e1cb1e3d4d28714f1b2d62a14759698c28`; `--version` prints `0.2.2-unknown`.

- source: commit `e46c69103086f73fcb1441906a3e1ed4dd6e7fe7` (branch `asert-mainnet-activation`), checked out without `.git`;
- directory, toolchain, `SKIP_WASM_BUILD=1`, package scope and the two conditions about git: the same as for 0.1.0 above.

The `Reproduce node binary` workflow built it twice with byte-identical results on 2026-12-26 (runs
[51975496952](https://github.com/PavelMuntyan/mfcoin-2/actions/runs/51975496952) and
[51975514629](https://github.com/PavelMuntyan/mfcoin-2/actions/runs/51975514629), job `package`).
Both print `DIFFERENT`, because the hash was not known yet and the expected value was all zeros; compare the `rebuilt` lines.
To repeat the check, run the workflow with this commit and this SHA-256 as inputs. The result for the whole workspace is a different file and is not the release.

`releases/mainnet.json` still names 0.1.0, because it records what the validators run. It changes to 0.2.2 after all of them
have been upgraded, before block 632,700.

## Verify Main Net genesis without starting a node

The live Main Net (`mfcoin2-mainnet-mfc20`) started from a genesis that carries balances migrated from the previous chain, so it cannot be regenerated from `production.mainnet.json` alone. Verify the published raw specification against that configuration instead:

```sh
curl -fsS https://mf.life/api/mainnet/chain-spec -o chain-spec-raw.json
MFC_MAINNET_RAW_SPEC=chain-spec-raw.json node scripts/verify-mainnet-genesis.mjs
```

The check requires:

- network ID `mfcoin2-mainnet-mfc20` and runtime `specVersion=117`;
- the exact four configured GRANDPA authority IDs in order, each with weight 1;
- the governance account derived from the configured 2-of-3 signatories;
- the configured rewards treasury, with a genesis balance, and the activation block;
- no sudo key or Aura authorities;
- total issuance equal to the sum of all genesis account balances.

Compare the raw-spec SHA-256 across every production host before launch. After validator 1 starts, pin and compare the resulting genesis hash everywhere else.

## Regression checks

```sh
cargo +1.88.0 test --workspace
node scripts/check-production.mjs
node scripts/check-production-rewards.mjs
cd packages/address && npm test
```

Some integration checks build and start isolated local nodes with public development keys. They must never be pointed at production secrets or real user data.

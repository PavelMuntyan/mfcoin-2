# Security policy

## Scope

Security reports are welcome for the node, runtime, native pallets, address codecs, reward relayer, public chain specifications and Main Net operations scripts in this repository. Wallet-specific reports belong in the [MFCoin wallet repository](https://github.com/PavelMuntyan/mfcoin-wallet).

## Reporting a vulnerability

Report privately through GitHub: [Report a vulnerability](https://github.com/PavelMuntyan/mfcoin-2/security/advisories/new) (GitHub Security Advisories). This is the only channel for security reports; do not open a public issue and do not send reports by e-mail or messengers. Include the affected commit, impact, reproduction steps and a minimal proof of concept where possible. Do not include real seed phrases, private keys, passport payloads, user records or production credentials in a report.

Do not test against private user data or disrupt public nodes. Use a local development chain for consensus, runtime and transaction proofs unless a public testnet test is explicitly coordinated.

## Bug bounty

Valid, previously unknown vulnerabilities in the scope above (and in the wallet, through its own repository) can be rewarded in MFC. The amount is decided individually for each report, by its impact, the quality of the report and the reproduction. There is no fixed price list. A reward requires:

- a private report through GitHub Security Advisories, as described above;
- no public disclosure before the fix and an agreed disclosure date;
- no harm to users, their funds or data, and no disruption of public nodes or Main Net;
- reproduction on a local development chain or a coordinated test network, not on Main Net.

Rewards are paid from the Development & security budget of the Treasury under its published approval rules. Good-faith research that follows these rules is welcome.

## Disclosure

Allow maintainers time to reproduce the issue, prepare a fix and coordinate any required governance or validator action before public disclosure. Security fixes should identify the affected runtime or source commit and include a reproducible verification path.

The public review history is documented in [docs/AUDIT.md](docs/AUDIT.md). That document is not a third-party security certification.

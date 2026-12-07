#!/usr/bin/env node
// Validate a release manifest. With --git, also require the recorded commits to exist locally
// and the binary commit to be an ancestor of (or equal to) the consensus commit.
import { readFileSync } from 'node:fs';
import { execFileSync } from 'node:child_process';

const args = process.argv.slice(2);
const checkGit = args.includes('--git');
const files = args.filter(arg => arg !== '--git');
if (!files.length) files.push('releases/mainnet.json');

const hex = length => new RegExp(`^[0-9a-f]{${length}}$`);
const sha256 = hex(64);
const commit = hex(40);
const hash32 = /^0x[0-9a-f]{64}$/;

export function validateManifest(manifest) {
  const errors = [];
  const need = (condition, message) => { if (!condition) errors.push(message); };
  need(manifest?.schema === 1, 'schema must be 1');
  need(/^[a-z0-9][a-z0-9.-]+$/.test(manifest?.release ?? ''), 'release must be a lowercase slug');
  need(typeof manifest?.network?.id === 'string' && manifest.network.id.length > 0, 'network.id is required');
  need(hash32.test(manifest?.network?.genesisHash ?? ''), 'network.genesisHash must be a 0x-prefixed 32-byte hash');
  need(/^https:\/\//.test(manifest?.source?.repository ?? ''), 'source.repository must be an https URL');
  need(commit.test(manifest?.source?.consensusCommit ?? ''), 'source.consensusCommit must be a full commit hash');
  need(commit.test(manifest?.source?.binaryCommit ?? ''), 'source.binaryCommit must be a full commit hash');
  need(/^\d+\.\d+\.\d+$/.test(manifest?.source?.toolchain ?? ''), 'source.toolchain must be an exact Rust version');
  need(sha256.test(manifest?.binary?.sha256 ?? ''), 'binary.sha256 must be 64 lowercase hex characters');
  need(typeof manifest?.binary?.reproduced === 'boolean', 'binary.reproduced must say whether the build was reproduced');
  need(sha256.test(manifest?.chainSpec?.sha256 ?? ''), 'chainSpec.sha256 must be 64 lowercase hex characters');
  need(sha256.test(manifest?.chainSpec?.consensusSha256 ?? ''), 'chainSpec.consensusSha256 must be 64 lowercase hex characters');
  const fields = manifest?.chainSpec?.consensusFields;
  need(Array.isArray(fields) && fields.includes('genesis') && fields.includes('id') && fields.includes('codeSubstitutes'), 'chainSpec.consensusFields must include id, genesis and codeSubstitutes');
  need(Number.isInteger(manifest?.runtime?.specVersion), 'runtime.specVersion must be an integer');
  const environment = manifest?.environment ?? {};
  need(typeof environment === 'object' && !Array.isArray(environment), 'environment must be an object');
  for (const [name, value] of Object.entries(environment)) {
    need(/^[A-Z][A-Z0-9_]*$/.test(name) && typeof value === 'string', `environment ${name} must be NAME: "string"`);
  }
  const checkpoints = manifest?.checkpoints ?? [];
  need(Array.isArray(checkpoints) && checkpoints.length > 0, 'at least one checkpoint is required');
  let previous = 0;
  for (const point of Array.isArray(checkpoints) ? checkpoints : []) {
    need(Number.isInteger(point?.number) && point.number > previous, `checkpoints must have increasing positive numbers (${point?.number})`);
    need(hash32.test(point?.hash ?? ''), `checkpoint #${point?.number} hash is invalid`);
    previous = point?.number ?? previous;
  }
  for (const item of manifest?.rejectedBinaries ?? []) {
    need(sha256.test(item?.sha256 ?? ''), 'rejectedBinaries entries need a sha256');
    need(item?.sha256 !== manifest?.binary?.sha256, 'the release binary is listed as rejected');
  }
  const gate = manifest?.testnetGate ?? {};
  need(['passed', 'not-applicable'].includes(gate.status), 'testnetGate.status must be passed or not-applicable');
  if (gate.status === 'passed') {
    need(hash32.test(gate.testnetGenesisHash ?? ''), 'a passed Testnet gate needs testnetGenesisHash');
    need(Number.isInteger(gate.upgradeBlock), 'a passed Testnet gate needs the Testnet upgradeBlock');
    need(/^\d{4}-\d{2}-\d{2}$/.test(gate.rollbackRehearsed ?? ''), 'a passed Testnet gate needs the rollbackRehearsed date');
  } else {
    need(typeof gate.reason === 'string' && gate.reason.length > 20, 'a not-applicable Testnet gate needs a reason');
  }
  return errors;
}

function gitChecks(manifest) {
  const errors = [];
  const git = (...command) => execFileSync('git', command, { stdio: ['ignore', 'pipe', 'ignore'] });
  for (const key of ['consensusCommit', 'binaryCommit']) {
    try { git('cat-file', '-e', `${manifest.source[key]}^{commit}`); } catch { errors.push(`source.${key} ${manifest.source[key]} is not in this repository`); }
  }
  if (!errors.length) {
    try { git('merge-base', '--is-ancestor', manifest.source.binaryCommit, manifest.source.consensusCommit); } catch { errors.push('source.binaryCommit is not an ancestor of source.consensusCommit'); }
  }
  return errors;
}

if (import.meta.url === `file://${process.argv[1]}`) {
  let failed = false;
  for (const file of files) {
    const manifest = JSON.parse(readFileSync(file, 'utf8'));
    const errors = validateManifest(manifest);
    if (!errors.length && checkGit) errors.push(...gitChecks(manifest));
    if (errors.length) { failed = true; for (const error of errors) console.error(`${file}: ${error}`); }
    else console.log(`${file}: release ${manifest.release} ok`);
  }
  process.exit(failed ? 1 : 0);
}

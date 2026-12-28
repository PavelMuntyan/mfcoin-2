#!/usr/bin/env node
// One table and one JSON from the raw files of the three measurements. Reads only; writes results.md and results.json.
//   node 90-collect.mjs OUTDIR [--weights source/weights.rs] [--label TEXT]
// Exit code: 0 PASS, 1 FAIL, 2 INCOMPLETE or not measured on the reference machine. A missing or unreadable value is
// never a pass.
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { createHash } from 'node:crypto';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const args = process.argv.slice(2);
const option = (name, fallback) => { const i = args.indexOf(name); return i < 0 ? fallback : args.splice(i, 2)[1]; };
const here = dirname(fileURLToPath(import.meta.url));
const weightsFile = option('--weights', join(here, 'source/weights.rs'));
const label = option('--label', '');
const out = args[0];
if (!out || !existsSync(out)) { console.error('usage: 90-collect.mjs OUTDIR'); process.exit(2); }

const ROWS = ['bind_pqc_key', 'rotate_pqc_key', 'unbind_pqc_key', 'set_binding_closed', 'request_unbind', 'cancel_unbind',
  'finish_unbind', 'set_recovery_allowed', 'check_legacy', 'check_hybrid'];
const WEIGHTS_SHA = '6dbe7553eb57697099b582b643f22df6ea4ecca4425d0ed328338f72701021fd'; // weights.rs of commit b8988a6
const REFERENCE_CPU = 'E3-1240 v3';
const PROPOSER_MS = 900; // the node builds a block for 1 s (service.rs) and stops 10 % earlier (sc-basic-authorship)
const problems = [];
const round = (x, n = 2) => Number(x.toFixed(n));

// --- weights.rs -------------------------------------------------------------------------------------------------
const source = readFileSync(weightsFile, 'utf8');
const sourceSha = createHash('sha256').update(source).digest('hex');
if (sourceSha !== WEIGHTS_SHA) problems.push(`weights.rs is not the file of b8988a6 (SHA-256 ${sourceSha})`);
const body = source.slice(source.indexOf('for SubstrateWeight<T>'), source.indexOf('impl WeightInfo for ()'));
const code = {};
for (const m of body.matchAll(/((?:\s*\/\/\/[^\n]*\n)+)\s*fn (\w+)\(\) -> Weight \{([\s\S]*?)\n\t\}/g)) {
  const [, doc, name, fn] = m;
  const time = fn.match(/from_parts\(([\d_]+), (\d+)\)/);
  const db = fn.match(/reads_writes\((\d+), (\d+)\)/) ?? (fn.match(/\.reads\((\d+)\)/) ? [0, fn.match(/\.reads\((\d+)\)/)[1], 0] : null);
  const earlier = doc.replace(/\s*\/\/\/\s*/g, ' ').match(/Node 1 runs: ([\d., ]+?) µs/);
  if (!time || !db || !earlier) { problems.push(`weights.rs: cannot read ${name}`); continue; }
  code[name] = { us: Number(time[1].replaceAll('_', '')) / 1e6, reads: Number(db[1]), writes: Number(db[2]),
    earlier: earlier[1].split(',').map(Number) };
}
if (Object.keys(code).sort().join() !== [...ROWS].sort().join()) problems.push('weights.rs does not have exactly the ten known rows');

// --- model limits from the weights --------------------------------------------------------------------------------
// ns: base extrinsic, all extensions of TxExtension with their storage (25 µs a read, 100 µs a write), then the call.
// Sources: frame-support 45.1.0, frame-system 45.0.0, pallet-transaction-payment 45.0.0, pallet-balances 46.0.0.
const R = 25_000, W = 100_000;
const model = (checkHybridUs) => {
  const pqc = checkHybridUs * 1000 + R + (R + 2 * W) + 2 * W;
  const rest = 570 + 430 + 455 + (3577 + R) + (6605 + R) + (7261 + R + W) + 3006 + (35_979 + R + W) + (4747 + R + W);
  const tx = 108_157 + pqc + rest;
  return { remark: Math.floor(1.5e9 / (tx + 1586 + 32 * 10.92)), transfer: Math.floor(1.5e9 / (tx + 39_051 + R + W)) };
};
const limits = code.check_hybrid ? model(code.check_hybrid.us) : {};
if (limits.remark !== 949 || limits.transfer !== 861) problems.push(`the weights give ${limits.remark} / ${limits.transfer} transactions a block, the delta document says 949 / 861`);

// --- raw files ----------------------------------------------------------------------------------------------------
const meta = (section) => {
  const f = join(out, section, 'meta.txt');
  if (!existsSync(f)) return null;
  const m = Object.fromEntries(readFileSync(f, 'utf8').split('\n').filter((l) => l.includes('=')).map((l) => [l.slice(0, l.indexOf('=')), l.slice(l.indexOf('=') + 1)]));
  if (m.complete !== '1' || m.exit !== '0') { problems.push(`${section}: the run did not finish (exit ${m.exit ?? 'unknown'})`); return { ...m, bad: true }; }
  if (!(Number(m.runs) >= 1)) { problems.push(`${section}: no number of runs`); return { ...m, bad: true }; }
  return m;
};
const files = (section, stem, runs) => Array.from({ length: runs }, (_, i) => join(out, section, `${stem}-${i + 1}.txt`));
const offReference = [];
const machine = (section, m) => {
  if (m.smoke !== '0' || !m.cpu_model?.includes(REFERENCE_CPU)) offReference.push(section);
};

// The CLI prints each benchmark twice (median slopes, least squares); the larger one counts.
const parseRun = (text) => {
  const got = {};
  for (const part of text.split(/^(?=Pallet: ")/m)) {
    const name = part.match(/^Pallet: "pallet_pqc_keys", Extrinsic: "(\w+)"/)?.[1];
    if (!name || !ROWS.includes(name)) continue;
    const us = [...part.matchAll(/^Time ~=\s+([\d.]+)\s*\n\s+(µs|ns|ms)/gm)].map((m) => Number(m[1]) * { ns: 1e-3, 'µs': 1, ms: 1e3 }[m[2]]);
    const max = (re) => Math.max(...[...part.matchAll(re)].map((m) => Number(m[1])));
    got[name] = { us: Math.max(...us), reads: max(/^Reads = (\d+)/gm), writes: max(/^Writes = (\d+)/gm) };
  }
  return got;
};

const result = { label, commit: 'b8988a6', weightsSha256: sourceSha, modelLimits: limits, weights: null, fills: [], problems };
const w = meta('weights');
if (w && !w.bad) {
  machine('weights', w);
  const runs = files('weights', 'run', Number(w.runs)).map((f) => {
    if (!existsSync(f)) { problems.push(`missing ${f}`); return {}; }
    return parseRun(readFileSync(f, 'utf8'));
  });
  if (runs.length < 5) problems.push(`weights: ${runs.length} runs, 5 are needed`);
  const rows = ROWS.filter((r) => code[r]).map((name) => {
    const values = runs.map((r) => r[name]);
    const c = code[name];
    if (values.some((v) => !v || ![v.us, v.reads, v.writes].every(Number.isFinite) || v.us <= 0)) {
      problems.push(`${name}: not in every run`);
      return { name, weightUs: c.us, verdict: 'MISSING' };
    }
    const us = values.map((v) => v.us), max = Math.max(...us);
    const reads = Math.max(...values.map((v) => v.reads)), writes = Math.max(...values.map((v) => v.writes));
    const storageOk = reads <= c.reads && writes <= c.writes;
    const verdict = max > c.us ? 'TOO LOW' : !storageOk ? 'STORAGE TOO LOW' : max * 1.1 > c.us ? 'OK, margin below 10 %' : 'OK';
    return { name, runsUs: us, maxUs: max, weightUs: c.us, ratio: round(max / c.us, 4), verdict,
      storage: { measured: [reads, writes], weights: [c.reads, c.writes] },
      // The rule of 2026-12-15: the largest of all Node 1 runs plus 10 %, rounded up to 0.1 µs.
      ruleUs: round(Math.ceil(round(Math.max(max, ...c.earlier) * 11, 6)) / 10, 1) };
  });
  result.weights = { meta: w, runs: runs.length, rows };
}

for (const kind of ['remark', 'transfer']) {
  const section = `fill-${kind}s`;
  const m = meta(section);
  if (!m || m.bad) continue;
  machine(section, m);
  try {
    const [natural, full] = ['natural', 'full'].map((x) => JSON.parse(readFileSync(join(out, section, `fill-${x}.json`), 'utf8')));
    for (const f of [natural, full]) if (f.kind !== kind || f.codeHash !== m.code_hash || f.spec !== 129 || f.tx !== 2) throw new Error('the fill file is from another run or runtime');
    const replays = {};
    for (const f of files(section, 'replay', Number(m.runs))) {
      for (const l of readFileSync(f, 'utf8').matchAll(/Block (\d+) with\s+(\d+) tx used\s+[\d.]+% of its weight \(\s*([\d,]+) of\s+([\d,]+) ns\)/g)) {
        const ns = (s) => Number(s.replaceAll(',', ''));
        (replays[l[1]] ??= []).push({ tx: Number(l[2]), took: ns(l[3]), weight: ns(l[4]) });
      }
    }
    const blocks = full.blocks.filter((b) => b.full).map((b) => {
      const r = replays[b.number] ?? [];
      if (r.length !== Number(m.runs) || r.some((x) => x.tx !== b.extrinsics)) throw new Error(`block ${b.number} was not replayed in every run`);
      const ms = r.map((x) => round(x.took / 1e6)), max = Math.max(...r.map((x) => x.took));
      return { number: b.number, txs: b.txs, bytes: b.bytes, failed: b.failed, finalized: b.finalized, finalitySeconds: b.finalitySeconds,
        endReason: b.endReason, replayMs: ms, maxMs: round(max / 1e6), weightMs: round(r[0].weight / 1e6), ratio: round(max / r[0].weight, 4) };
    });
    const why = [];
    if (blocks.length < 3) why.push(`${blocks.length} full blocks, 3 needed`);
    if (Number(m.runs) < 5) why.push(`${m.runs} replays, 5 needed`);
    if (blocks.some((b) => b.txs !== limits[kind])) why.push(`full blocks hold ${[...new Set(blocks.map((b) => b.txs))].join('/')}, model ${limits[kind]}`);
    if (blocks.some((b) => b.failed)) why.push('failed transactions in a block');
    if (blocks.some((b) => !b.finalized)) why.push('a block was not finalized');
    if (full.included !== full.submitted) why.push('not all transactions were included');
    const over = blocks.some((b) => b.ratio > 1);
    const best = natural.blocks.reduce((a, b) => (b.txs > (a?.txs ?? 0) ? b : a), null);
    result.fills.push({ kind, meta: m, submitted: full.submitted, included: full.included, blocks, why,
      natural: best && { most: best.txs, endReason: best.endReason, buildMs: best.buildMs },
      verdict: over ? 'OVER WEIGHT' : why.length ? 'CHECK' : 'OK' });
  } catch (e) { problems.push(`${section}: ${e.message}`); }
}

// --- verdict ------------------------------------------------------------------------------------------------------
if (!result.weights) problems.push('weights: not measured');
for (const k of ['remark', 'transfer']) if (!result.fills.some((f) => f.kind === k)) problems.push(`fill with ${k}s: not measured`);
for (const f of result.fills) for (const x of f.why) problems.push(`fill with ${f.kind}s: ${x}`);
const tooLow = (result.weights?.rows ?? []).filter((r) => r.verdict.endsWith('TOO LOW')).map((r) => r.name);
const over = result.fills.filter((f) => f.verdict === 'OVER WEIGHT').map((f) => f.kind);
result.offReference = offReference;
result.verdict = tooLow.length || over.length ? 'FAIL' : problems.length ? 'INCOMPLETE' : offReference.length ? 'NOT THE REFERENCE MACHINE' : 'PASS';

const md = [];
if (label) md.push(`> **${label}**`, '');
md.push(`# Runtime candidate 129 (b8988a6): measurement`, '', `**Verdict: ${result.verdict}**`, '');
if (offReference.length) md.push(`Not measured on the reference machine: ${offReference.join(', ')}.`, '');
if (tooLow.length) md.push(`Weights to raise: ${tooLow.join(', ')}.`, '');
if (problems.length) md.push('Open points:', ...problems.map((p) => `- ${p}`), '');
if (result.weights) {
  const n = result.weights.runs;
  md.push('## Weights, µs', '', `${n} runs, 50 steps, 20 repeats each. Binary SHA-256 \`${w.bench_sha256}\`. ${w.mode}. ${w.cpu_model}. ${w.started} to ${w.finished}.`, '',
    `| Call | ${Array.from({ length: n }, (_, i) => `Run ${i + 1}`).join(' | ')} | Largest | weights.rs | Ratio | Reads/writes measured | in weights.rs | Verdict | Largest of all Node 1 runs + 10 % |`,
    `|---|${'---|'.repeat(n + 7)}`);
  for (const r of result.weights.rows) md.push(r.runsUs
    ? `| \`${r.name}\` | ${r.runsUs.map((x) => round(x, 3)).join(' | ')} | ${round(r.maxUs, 3)} | ${r.weightUs} | ${(r.ratio * 100).toFixed(1)} % | ${r.storage.measured.join('/')} | ${r.storage.weights.join('/')} | ${r.verdict} | ${r.ruleUs} |`
    : `| \`${r.name}\` | ${'– | '.repeat(n)}– | ${r.weightUs} | – | – | – | ${r.verdict} | – |`);
  md.push('');
}
for (const f of result.fills) {
  md.push(`## Blocks filled with hybrid ${f.kind}s: ${f.verdict}`, '',
    `Node SHA-256 \`${f.meta.node_sha256}\`, producer \`${f.meta.producer_sha256}\`, runtime \`${f.meta.code_hash}\`. ${f.included} of ${f.submitted} transactions included. Each block executed ${f.meta.runs} × 20 times. ${f.meta.started} to ${f.meta.finished}.`, '',
    '| Block | Transactions | Model | Bytes | Execution, largest mean, ms | Weight, ms | Ratio | Finalized after, s |', '|---|---|---|---|---|---|---|---|');
  for (const b of f.blocks) md.push(`| ${b.number} | ${b.txs} | ${limits[f.kind]} | ${b.bytes} | ${b.maxMs} | ${b.weightMs} | ${(b.ratio * 100).toFixed(1)} % | ${b.finalized ? b.finalitySeconds : 'NO'} |`);
  md.push('');
  if (f.natural) md.push(`Unmodified node on this machine, which stops building after ${PROPOSER_MS} ms: at most ${f.natural.most} transactions in a block (${f.natural.buildMs ?? '?'} ms, end reason ${f.natural.endReason ?? 'unknown'}). For information, not part of the verdict.`, '');
}
writeFileSync(join(out, 'results.md'), `${md.join('\n')}\n`);
writeFileSync(join(out, 'results.json'), `${JSON.stringify(result, null, 2)}\n`);
console.log(md.join('\n'));
process.exit(result.verdict === 'PASS' ? 0 : result.verdict === 'FAIL' ? 1 : 2);

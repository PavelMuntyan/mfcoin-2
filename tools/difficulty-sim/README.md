# Difficulty simulator

Models MFChain block production under the timestamp rules of runtime 117 and compares the current 60-block retarget with ASERT and LWMA. See [docs/DIFFICULTY-PROTECTION.md](../../docs/DIFFICULTY-PROTECTION.md).

```sh
python3 sim.py 6        # all scenarios, 6 seeds, writes results.json
python3 sweep.py        # the table in the design document, with MinimumPeriod 3 s and 1 s
```

Pure Python 3, no dependencies. Results are medians over seeds; set the seed count as the first argument of sim.py.

## ASERT reference

`asert_ref.py` is the integer reference for the rule in `node/src/pow.rs`. It self-tests the
formula and rewrites `asert_vectors.txt`; the node test `asert_matches_the_reference_vectors`
reads that file. Change both together.

    python3 tools/difficulty-sim/asert_ref.py

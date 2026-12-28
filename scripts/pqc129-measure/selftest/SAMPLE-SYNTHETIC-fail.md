> **SYNTHETIC DATA: made up for the self-test, not a measurement**

# Runtime candidate 129 (b8988a6): measurement

**Verdict: FAIL**

Weights to raise: check_hybrid.

## Weights, µs

5 runs, 50 steps, 20 repeats each. Binary SHA-256 `cdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcd`. SYNTHETIC. Intel(R) Xeon(R) CPU E3-1240 v3 @ 3.40GHz. 2000-01-01T00:00:00Z to 2000-01-01T00:10:00Z.

| Call | Run 1 | Run 2 | Run 3 | Run 4 | Run 5 | Largest | weights.rs | Ratio | Reads/writes measured | in weights.rs | Verdict | Largest of all Node 1 runs + 10 % |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| `bind_pqc_key` | 555.5 | 557.8 | 560 | 562.2 | 564.5 | 564.5 | 638 | 88.5 % | 4/2 | 4/2 | OK | 637.9 |
| `rotate_pqc_key` | 515.8 | 517.9 | 520 | 522.1 | 524.2 | 524.2 | 599.5 | 87.4 % | 3/4 | 4/4 | OK | 599.5 |
| `unbind_pqc_key` | 97.22 | 97.61 | 98 | 98.39 | 98.78 | 98.78 | 110.3 | 89.6 % | 3/5 | 3/6 | OK | 110.3 |
| `set_binding_closed` | 18.65 | 18.72 | 18.8 | 18.88 | 18.95 | 18.95 | 21.4 | 88.5 % | 1/1 | 1/1 | OK | 21.4 |
| `request_unbind` | 34.72 | 34.86 | 35 | 35.14 | 35.28 | 35.28 | 39.8 | 88.6 % | 4/1 | 4/1 | OK | 39.8 |
| `cancel_unbind` | 29.16 | 29.28 | 29.4 | 29.52 | 29.64 | 29.64 | 33.6 | 88.2 % | 1/2 | 1/2 | OK | 33.6 |
| `finish_unbind` | 93.25 | 93.62 | 94 | 94.38 | 94.75 | 94.75 | 127.1 | 74.6 % | 3/5 | 3/5 | OK | 127.1 |
| `set_recovery_allowed` | 38.89 | 39.04 | 39.2 | 39.36 | 39.51 | 39.51 | 43.7 | 90.4 % | 2/3 | 2/3 | OK | 43.7 |
| `check_legacy` | 6.646 | 6.673 | 6.7 | 6.727 | 6.754 | 6.754 | 7.8 | 86.6 % | 1/0 | 1/0 | OK | 7.8 |
| `check_hybrid` | 474.2 | 540.3 | 478 | 479.9 | 481.8 | 540.3 | 531.9 | 101.6 % | 1/0 | 1/0 | TOO LOW | 594.4 |

## Blocks filled with hybrid remarks: OK

Node SHA-256 `cdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcd`, producer `cdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcd`, runtime `0xabababababababababababababababababababababababababababababababab`. 1000 of 1000 transactions included. Each block executed 5 × 20 times. 2000-01-01T00:00:00Z to 2000-01-01T00:10:00Z.

| Block | Transactions | Model | Bytes | Execution, largest mean, ms | Weight, ms | Ratio | Finalized after, s |
|---|---|---|---|---|---|---|---|
| 41 | 949 | 949 | 3278795 | 905 | 1500.5 | 60.3 % | 1.5 |
| 42 | 949 | 949 | 3278795 | 905 | 1500.5 | 60.3 % | 1.5 |
| 43 | 949 | 949 | 3278795 | 905 | 1500.5 | 60.3 % | 1.5 |

Unmodified node on this machine, which stops building after 900 ms: at most 700 transactions in a block (1000 ms, end reason HitDeadline). For information, not part of the verdict.

## Blocks filled with hybrid transfers: OK

Node SHA-256 `cdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcd`, producer `cdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcd`, runtime `0xabababababababababababababababababababababababababababababababab`. 1000 of 1000 transactions included. Each block executed 5 × 20 times. 2000-01-01T00:00:00Z to 2000-01-01T00:10:00Z.

| Block | Transactions | Model | Bytes | Execution, largest mean, ms | Weight, ms | Ratio | Finalized after, s |
|---|---|---|---|---|---|---|---|
| 41 | 861 | 861 | 2974755 | 905 | 1500.5 | 60.3 % | 1.5 |
| 42 | 861 | 861 | 2974755 | 905 | 1500.5 | 60.3 % | 1.5 |
| 43 | 861 | 861 | 2974755 | 905 | 1500.5 | 60.3 % | 1.5 |

Unmodified node on this machine, which stops building after 900 ms: at most 700 transactions in a block (1000 ms, end reason HitDeadline). For information, not part of the verdict.


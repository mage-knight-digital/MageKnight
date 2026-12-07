# Combat search benchmark

Run `cargo run --release -p mk-combat-search -- 10000 --dfs-only` from the
Rust workspace to compare the seeded DFS cases. Omit `--dfs-only` to include the
other search methods. DFS uses the same solver as `mk-engine`; the reported seed
and DFS times are measured separately.

## Solver consolidation measurement

On an arm64 macOS host with Rust 1.95.0, the original tool DFS and the shared
engine DFS were run alternately three times with a 10,000-node limit and 1,000
seed rollouts per scenario. The original tool was built as a temporary binary
against the same engine and locked dependencies. Across all ten built-in cases,
non-timing output, including paths, matched on each run. Seed scores also matched.

Summed DFS times over the ten cases were 1,508, 1,535, and 1,511 ms for the
original tool and 1,502, 1,505, and 1,514 ms for the engine-backed tool. The
median changed from 1,511 to 1,505 ms (about 0.4% faster, within measurement
noise). These are local single-host timings, not a general performance guarantee.
The first three cases completed; the remaining seven hit the node limit.

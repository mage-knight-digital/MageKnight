# Attention / PPO feasibility experiment

This isolated, non-production experiment compares a reduced Candle model with
the same operations in PyTorch. It does not load the Mage Knight policy. Inputs
and initial weights are deterministic, with batch size 3, width 4, up to three
entities and three actions. The fixture includes an empty entity pool, different
padding lengths and an action mask. Rust asserts that perturbing padded entity
values does not affect outputs and that its gradient is finite and nonzero.
The comparison checks logits, values, scalar loss and all weight gradients.

Requirements: Rust, Python with PyTorch, and on Apple GPU a working Metal
toolchain. Run from this directory:

```sh
cargo build --release --locked
RAYON_NUM_THREADS=1 python compare.py --device cpu --iterations 1000
cargo build --release --locked --features metal
RAYON_NUM_THREADS=1 python compare.py --device mps --iterations 200
python -m unittest test_compare
```

The script uses the local release binary. It alternates execution order across
four samples by default and prints each order and raw timing (`--samples`
changes the sample count). It warms up each implementation and
times repeated forward/backward graphs with fixed weights, not optimizer steps
or full environment interaction. PyTorch is set to one CPU thread; the Rayon
environment variable limits Candle's Rayon thread pool. GPU timing is
synchronized. Each operation also creates fixture tensors, so treat these
numbers as a reproducible microbenchmark, not model throughput or a production
framework comparison. The script requires agreement within absolute `2e-6`
and relative `1e-4` and exits nonzero on disagreement.

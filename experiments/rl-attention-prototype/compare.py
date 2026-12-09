"""Compare the reduced Candle experiment to the same PyTorch operations."""

import argparse
import json
import subprocess
import time
from pathlib import Path

import torch

B, E, A, D = 3, 3, 3, 4


def compute(weight, device):
    entities = torch.tensor(
        [((i % 11) - 5) * 0.1 for i in range(B * E * D)], device=device
    ).reshape(B, E, D)
    actions = torch.tensor(
        [((i % 7) - 3) * 0.12 for i in range(B * A * D)], device=device
    ).reshape(B, A, D)
    entity_counts = [2, 1, 0]
    action_counts = [3, 2, 1]
    entity_mask = torch.tensor(
        [[int(i < n) for i in range(E)] for n in entity_counts], device=device
    )
    key_mask = torch.tensor(
        [[0.0 if i < max(n, 1) else -10000.0 for i in range(E)] for n in entity_counts],
        device=device,
    )
    action_mask = torch.tensor(
        [[0.0 if i < n else -10000.0 for i in range(A)] for n in action_counts],
        device=device,
    )
    encoded = entities @ weight
    self_scores = encoded @ encoded.transpose(1, 2) / 2 + key_mask[:, None, :]
    self_values = (self_scores.softmax(dim=2) @ encoded) * entity_mask[:, :, None]
    queries = actions @ weight
    cross_scores = queries @ self_values.transpose(1, 2) / 2 + key_mask[:, None, :]
    context = cross_scores.softmax(dim=2) @ self_values
    logits = (queries * context).sum(dim=2) / 2 + action_mask
    values = self_values.sum(dim=(1, 2)) / 8
    logp = logits.log_softmax(dim=1)
    chosen = logp.gather(1, torch.tensor([[1], [0], [0]], device=device)).squeeze(1)
    old = torch.tensor([-1.0, -0.5, 0.0], device=device)
    advantages = torch.tensor([0.7, -0.4, 0.2], device=device)
    targets = torch.tensor([0.3, -0.2, 0.1], device=device)
    ratios = (chosen - old).exp()
    policy = -torch.minimum(
        ratios * advantages, ratios.clamp(0.8, 1.2) * advantages
    ).mean()
    critic = (values - targets).square().mean()
    entropy = -(logp.exp() * logp).sum(dim=1).mean()
    return logits, values, policy + 0.5 * critic - 0.01 * entropy


def synchronize(device):
    if device == "mps":
        torch.mps.synchronize()


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--device", choices=["cpu", "mps"], default="cpu")
    parser.add_argument("--iterations", type=int, default=1000)
    parser.add_argument("--samples", type=int, default=4)
    args = parser.parse_args()
    if args.iterations < 1 or args.samples < 2:
        parser.error("iterations must be positive and samples must be at least two")
    torch.set_num_threads(1)
    initial = [0.7 if i // D == i % D else (i - 7) * 0.015 for i in range(D * D)]
    weight = torch.tensor(initial, device=args.device, requires_grad=True).reshape(D, D)
    logits, values, loss = compute(weight, args.device)
    gradient = torch.autograd.grad(loss, weight)[0]
    assert torch.isfinite(gradient).all() and gradient.abs().max() > 0
    candle_device = "metal" if args.device == "mps" else "cpu"
    differences = {}

    def measure_candle():
        reference = json.loads(
            subprocess.check_output(
                [
                    str(
                        Path(__file__).parent / "target/release/rl-attention-prototype"
                    ),
                    str(args.iterations),
                    candle_device,
                ],
                text=True,
            )
        )
        for name, actual in [
            ("logits", logits.flatten()),
            ("values", values),
            ("loss", loss),
            ("gradient", gradient.flatten()),
        ]:
            expected = torch.tensor(reference[name], device=args.device)
            differences[name] = max(
                differences.get(name, 0.0), (actual - expected).abs().max().item()
            )
            torch.testing.assert_close(actual, expected, rtol=1e-4, atol=2e-6)
        return reference["seconds"]

    def measure_pytorch():
        for _ in range(20):
            torch.autograd.grad(compute(weight, args.device)[2], weight)
        synchronize(args.device)
        start = time.perf_counter()
        for _ in range(args.iterations):
            torch.autograd.grad(compute(weight, args.device)[2], weight)
        synchronize(args.device)
        return time.perf_counter() - start

    samples = []
    for index in range(args.samples):
        order = ["candle", "pytorch"] if index % 2 == 0 else ["pytorch", "candle"]
        sample = {"order": order}
        for framework in order:
            sample[f"{framework}_seconds"] = (
                measure_candle() if framework == "candle" else measure_pytorch()
            )
        samples.append(sample)
    print(
        json.dumps(
            {
                "device": args.device,
                "torch": torch.__version__,
                "max_abs_differences": differences,
                "iterations": args.iterations,
                "samples": samples,
            },
            indent=2,
        )
    )


if __name__ == "__main__":
    main()

"""Distributional critic head and Entity Transformer components (#1704, #1674)."""

from __future__ import annotations

from typing import Any

import numpy as np
import torch
from torch import nn
import torch.nn.functional as F


def symexp(x: torch.Tensor) -> torch.Tensor:
    """Inverse of symlog: sign(x) * (exp(|x|) - 1)."""
    return torch.sign(x) * torch.expm1(x.abs())


class DistributionalValueHead(nn.Module):
    """Symlog-spaced categorical critic with linear-space two-hot interpolation.

    Projects hidden state representations to ``num_bins`` logits over fixed
    symlog-spaced bin centers ``c_k = symexp(b_k)`` and recovers unbiased
    linear-space expectations ``E[V] = sum_k softmax(logits)_k * c_k``.
    """

    bin_symlog: torch.Tensor
    bin_centers: torch.Tensor

    def __init__(
        self,
        in_dim: int,
        num_bins: int = 65,
        symlog_max: float = 6.5,
    ) -> None:
        super().__init__()
        if (
            isinstance(num_bins, bool)
            or not isinstance(num_bins, int)
            or num_bins < 3
            or num_bins % 2 == 0
        ):
            raise ValueError(f"num_bins must be an odd integer >= 3, got {num_bins!r}")
        if symlog_max <= 0.0:
            raise ValueError(f"symlog_max must be > 0, got {symlog_max}")

        self.num_bins = int(num_bins)
        self.symlog_max = float(symlog_max)
        self.proj = nn.Linear(in_dim, self.num_bins)
        nn.init.zeros_(self.proj.weight)
        nn.init.zeros_(self.proj.bias)

        mid = self.num_bins // 2
        half = torch.linspace(0.0, self.symlog_max, mid + 1, dtype=torch.float32)
        half[0] = 0.0
        bin_symlog = torch.cat([-half[1:].flip(0), half])
        bin_centers = symexp(bin_symlog)
        bin_centers[mid] = 0.0

        if not torch.isfinite(bin_centers).all():
            raise ValueError(
                f"symlog_max={self.symlog_max} produced non-finite bin centers"
            )
        if not (bin_centers[1:] > bin_centers[:-1]).all():
            raise ValueError(
                f"bin_centers must be strictly increasing for num_bins={self.num_bins}, "
                f"symlog_max={self.symlog_max}"
            )

        self.register_buffer("bin_symlog", bin_symlog)
        self.register_buffer("bin_centers", bin_centers)

    def forward(self, state_repr: torch.Tensor) -> torch.Tensor:
        """Return raw categorical logits of shape ``(..., num_bins)``."""
        return self.proj(state_repr)

    def expected_value(self, value_logits: torch.Tensor) -> torch.Tensor:
        """Compute linear-space expected value in float32 from value logits."""
        logits = value_logits.float()
        probs = torch.softmax(logits, dim=-1)
        centers = self.bin_centers.to(device=logits.device, dtype=torch.float32)
        return (probs * centers).sum(dim=-1)

    def target_probs(self, targets: torch.Tensor) -> torch.Tensor:
        """Encode scalar targets as linear-space two-hot bin probabilities."""
        y = targets.float()
        centers = self.bin_centers.to(device=y.device, dtype=torch.float32)
        y_clamped = y.clamp(min=centers[0], max=centers[-1])

        # Bracket centers[k] <= y_clamped <= centers[k + 1]
        k = (torch.bucketize(y_clamped, centers, right=True) - 1).clamp(
            min=0, max=self.num_bins - 2,
        )
        c_lo = centers[k]
        c_hi = centers[k + 1]
        w_hi = ((y_clamped - c_lo) / (c_hi - c_lo)).clamp(min=0.0, max=1.0)
        w_lo = 1.0 - w_hi

        probs = torch.zeros(
            *y.shape, self.num_bins, device=y.device, dtype=torch.float32,
        )
        probs.scatter_(-1, k.unsqueeze(-1), w_lo.unsqueeze(-1))
        probs.scatter_(-1, (k + 1).unsqueeze(-1), w_hi.unsqueeze(-1))
        return probs

    def loss(
        self,
        value_logits: torch.Tensor,
        targets: torch.Tensor,
        reduction: str = "mean",
    ) -> torch.Tensor:
        """Compute distributional cross-entropy loss in float32."""
        logits = value_logits.float()
        target_p = self.target_probs(targets.detach())
        log_probs = F.log_softmax(logits, dim=-1)
        per_sample = -(target_p * log_probs).sum(dim=-1)
        if reduction == "none":
            return per_sample
        if reduction == "sum":
            return per_sample.sum()
        if reduction == "mean":
            return per_sample.mean()
        raise ValueError(f"Unsupported reduction: {reduction!r}")


def _read_step_field(step: Any, name: str) -> Any:
    attr = getattr(step, name)
    return attr() if callable(attr) else attr


def encoded_step_to_batch_dict(step: Any) -> dict[str, Any]:
    """Pack a single ``PyEncodedStepV2`` or ``EncodedStepV2`` into a ``B=1`` v2 batch dict."""
    entity_types = _read_step_field(step, "entity_types")
    action_ids = _read_step_field(step, "action_ids")
    max_entities = int(entity_types.shape[0])
    max_actions = int(action_ids.shape[0])
    return {
        "state_scalars": _read_step_field(step, "state_scalars")[None, :],
        "state_ids": _read_step_field(step, "state_ids")[None, :],
        "entity_types": entity_types[None, :],
        "entity_ids": _read_step_field(step, "entity_ids")[None, :, :],
        "entity_scalars": _read_step_field(step, "entity_scalars")[None, :, :],
        "entity_counts": np.array([max_entities], dtype=np.int32),
        "action_ids": action_ids,
        "action_scalars": _read_step_field(step, "action_scalars"),
        "action_target_entity_idx": _read_step_field(step, "action_target_entity_idx"),
        "action_secondary_entity_idx": _read_step_field(step, "action_secondary_entity_idx"),
        "action_counts": np.array([max_actions], dtype=np.int32),
        "action_target_offsets": _read_step_field(step, "action_target_offsets"),
        "action_target_ids": _read_step_field(step, "action_target_ids"),
        "action_target_entity_offsets": _read_step_field(step, "action_target_entity_offsets"),
        "action_target_entity_indices": _read_step_field(step, "action_target_entity_indices"),
        "max_entities": max_entities,
        "max_actions": max_actions,
    }

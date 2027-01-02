"""Distributional critic head and Entity Transformer components (#1704, #1674)."""

from __future__ import annotations

from collections.abc import Callable
from typing import Any

import numpy as np
import torch
from torch import nn
import torch.nn.functional as F

from .features import (
    ACTION_ID_COUNT,
    ACTION_SCALAR_DIM,
    ENTITY_ID_COUNT_V2,
    ENTITY_SCALAR_DIM_V2,
    NUM_ENTITY_TYPES_V2,
    STATE_ID_COUNT_V2,
    STATE_SCALAR_DIM_V2,
)
from .vocabularies import (
    ACTION_TYPE_VOCAB,
    CARD_VOCAB,
    ENEMY_VOCAB,
    MODE_VOCAB,
    SITE_VOCAB,
    SKILL_VOCAB,
    SOURCE_VOCAB,
    TERRAIN_VOCAB,
    UNIT_VOCAB,
)

HERO_VOCAB_SIZE = 8  # 0 = <UNK>, 1..=7 = mk_features::v2::encode_hero(Hero)


def _bucket_pad_size(length: int, multiple: int) -> int:
    """Round ``length`` up to a positive multiple of ``multiple`` for fixed-bucket GPU kernels."""
    if multiple <= 1:
        return length
    if length <= 0:
        return multiple
    return ((length + multiple - 1) // multiple) * multiple


def _to_tensor(value: Any, device: torch.device, dtype: torch.dtype) -> torch.Tensor:
    """Zero-copy wrap arrays/tensors and move/cast only when needed."""
    tensor = torch.as_tensor(value)
    if tensor.dtype != dtype or tensor.device != device:
        tensor = tensor.to(device=device, dtype=dtype)
    return tensor


def _to_float_tensor(value: Any, device: torch.device) -> torch.Tensor:
    return _to_tensor(value, device, torch.float32)


def _to_long_tensor(value: Any, device: torch.device) -> torch.Tensor:
    return _to_tensor(value, device, torch.long)


def expand_csr_gather_indices(
    starts: torch.Tensor,
    counts: torch.Tensor,
    *,
    output_size: int | None = None,
) -> tuple[torch.Tensor, torch.Tensor]:
    """Expand per-slot CSR ``(starts, counts)`` into flat ``(slot_idx, gather_idx)`` pairs.

    Passing ``output_size`` avoids an implicit CUDA stream synchronization inside
    ``torch.repeat_interleave`` when ``counts`` lives on GPU.
    """
    device = counts.device
    if output_size == 0:
        empty = torch.empty((0,), device=device, dtype=torch.long)
        return empty, empty
    slot_idx = torch.repeat_interleave(
        torch.arange(counts.shape[0], device=device, dtype=torch.long),
        counts,
        output_size=output_size,
    )
    if output_size is None and slot_idx.numel() == 0:
        return slot_idx, slot_idx
    total = output_size if output_size is not None else slot_idx.shape[0]
    slot_base = counts.cumsum(0) - counts
    local_pos = (
        torch.arange(total, device=device, dtype=torch.long)
        - slot_base[slot_idx]
    )
    return slot_idx, starts[slot_idx] + local_pos


def symexp(x: torch.Tensor) -> torch.Tensor:
    """Inverse of symlog: sign(x) * (exp(|x|) - 1)."""
    return torch.sign(x) * torch.expm1(x.abs())


def _checked_csr_output_size(
    raw_offsets: Any,
    payload_len: int,
    batch_size: int,
    max_actions: int,
    *,
    name: str,
) -> int:
    """Validate CSR offset span sum against ``payload_len`` on CPU/NumPy (zero GPU syncs)."""
    if payload_len == 0 or torch.compiler.is_compiling():
        return payload_len
    if isinstance(raw_offsets, torch.Tensor):
        if raw_offsets.device.type != "cpu":
            return payload_len
        o2d_np = raw_offsets.detach().numpy().reshape(batch_size, max_actions + 1)
    else:
        o2d_np = np.asarray(raw_offsets).reshape(batch_size, max_actions + 1)
    total = int(np.maximum(o2d_np[:, 1:] - o2d_np[:, :-1], 0).sum())
    if total != payload_len:
        raise ValueError(
            f"{name}: CSR offset span total ({total}) does not match "
            f"payload length ({payload_len})"
        )
    return payload_len


def _pool_masked_csr(
    offsets: torch.Tensor,
    action_mask: torch.Tensor,
    gather_fn: Callable[[torch.Tensor, torch.Tensor], torch.Tensor],
    *,
    batch_size: int,
    max_actions: int,
    feature_dim: int,
    dtype: torch.dtype,
    device: torch.device,
    output_size: int | None = None,
) -> tuple[torch.Tensor, torch.Tensor]:
    """Mean-pool variable-length CSR payloads per valid action slot."""
    offsets_2d = offsets.reshape(batch_size, max_actions + 1)
    starts = offsets_2d[:, :-1].reshape(-1)
    ends = offsets_2d[:, 1:].reshape(-1)
    valid_mask = action_mask.reshape(-1)
    raw_counts = (ends - starts).clamp(min=0)
    counts = raw_counts * valid_mask.to(torch.long)
    slot_idx, gather_idx = expand_csr_gather_indices(
        starts, raw_counts, output_size=output_size,
    )
    pooled = torch.zeros(batch_size * max_actions, feature_dim, device=device, dtype=dtype)
    has_items = output_size > 0 if output_size is not None else slot_idx.numel() > 0
    if has_items:
        gathered = gather_fn(slot_idx, gather_idx).to(dtype=dtype)
        pooled.index_add_(0, slot_idx, gathered)
        pooled = pooled / raw_counts.clamp(min=1).unsqueeze(-1).to(dtype)
        pooled = pooled * valid_mask.unsqueeze(-1).to(dtype)
    return pooled, counts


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


class PreLNTransformerBlock(nn.Module):
    """Pre-LN Transformer block using ``F.scaled_dot_product_attention``."""

    def __init__(self, d_model: int, n_heads: int, ffn_mult: int = 4) -> None:
        super().__init__()
        if d_model <= 0 or n_heads < 1 or d_model % n_heads != 0 or ffn_mult < 1:
            raise ValueError(
                f"Invalid transformer block dims: d_model={d_model}, n_heads={n_heads}, ffn_mult={ffn_mult}"
            )
        self.d_model = d_model
        self.n_heads = n_heads
        self.head_dim = d_model // n_heads

        self.norm1 = nn.LayerNorm(d_model)
        self.qkv_proj = nn.Linear(d_model, 3 * d_model)
        self.out_proj = nn.Linear(d_model, d_model)

        self.norm2 = nn.LayerNorm(d_model)
        self.ffn = nn.Sequential(
            nn.Linear(d_model, ffn_mult * d_model),
            nn.GELU(),
            nn.Linear(ffn_mult * d_model, d_model),
        )

    def forward(self, x: torch.Tensor, attn_mask: torch.Tensor) -> torch.Tensor:
        """Apply Pre-LN self-attention + Pre-LN FFN.

        Args:
            x: ``(B, S, d_model)`` token sequence with ``[CLS]`` at slot 0.
            attn_mask: ``(B, 1, 1, S)`` boolean mask (``True = ATTEND``, ``False = IGNORE``).
        """
        b, s, d = x.shape
        h = self.norm1(x)
        qkv = self.qkv_proj(h).view(b, s, 3, self.n_heads, self.head_dim)
        q, k, v = qkv.unbind(dim=2)
        q = q.transpose(1, 2)
        k = k.transpose(1, 2)
        v = v.transpose(1, 2)
        attn_out = F.scaled_dot_product_attention(q, k, v, attn_mask=attn_mask)
        attn_out = attn_out.transpose(1, 2).contiguous().view(b, s, d)
        x = x + self.out_proj(attn_out)
        x = x + self.ffn(self.norm2(x))
        return x


class PointerActionHead(nn.Module):
    """Pointer + multi-target CSR + cross-attention residual action scoring head."""

    def __init__(self, d_model: int, n_heads: int, emb_dim: int) -> None:
        super().__init__()
        if d_model <= 0 or n_heads < 1 or d_model % n_heads != 0:
            raise ValueError(f"Invalid PointerActionHead dims: d_model={d_model}, n_heads={n_heads}")
        self.d_model = d_model
        self.n_heads = n_heads
        self.head_dim = d_model // n_heads

        action_in_dim = 7 * emb_dim + ACTION_SCALAR_DIM
        self.action_proj = nn.Sequential(
            nn.Linear(action_in_dim, d_model),
            nn.LayerNorm(d_model),
        )

        self.no_primary_emb = nn.Parameter(torch.randn(d_model) * 0.02)
        self.no_secondary_emb = nn.Parameter(torch.randn(d_model) * 0.02)

        self.cross_q_norm = nn.LayerNorm(d_model)
        self.cross_kv_norm = nn.LayerNorm(d_model)
        self.cross_q_proj = nn.Linear(d_model, d_model)
        self.cross_kv_proj = nn.Linear(d_model, 2 * d_model)
        self.cross_out_proj = nn.Linear(d_model, d_model)

        self.fusion_mlp = nn.Sequential(
            nn.Linear(5 * d_model, d_model),
            nn.LayerNorm(d_model),
            nn.GELU(),
            nn.Linear(d_model, 1),
        )
        nn.init.normal_(self.fusion_mlp[-1].weight, std=0.01)
        nn.init.zeros_(self.fusion_mlp[-1].bias)

    def _score_with_primary(
        self,
        action_raw: torch.Tensor,
        tokens: torch.Tensor,
        token_mask: torch.Tensor,
        action_mask: torch.Tensor,
        primary_ctx: torch.Tensor,
        secondary_entity_idx: torch.Tensor,
        batch_idx: torch.Tensor,
    ) -> torch.Tensor:
        b, max_a, _ = action_raw.shape
        action_repr = self.action_proj(action_raw)  # (B, max_A, d_model)

        # Secondary pointer (AssignBanner, AssignDamageToUnit, UseBannerFear).
        has_secondary = (secondary_entity_idx >= 0) & action_mask
        safe_secondary = torch.where(has_secondary, secondary_entity_idx + 1, 0)
        gathered_secondary = tokens[batch_idx, safe_secondary]
        no_sec = self.no_secondary_emb.to(dtype=tokens.dtype).view(1, 1, -1)
        secondary_ctx = torch.where(has_secondary.unsqueeze(-1), gathered_secondary, no_sec)

        # Pre-LN SDPA cross-attention residual: q = action_repr, k = v = tokens.
        q_normed = self.cross_q_norm(action_repr)
        kv_normed = self.cross_kv_norm(tokens)
        q = (
            self.cross_q_proj(q_normed)
            .view(b, max_a, self.n_heads, self.head_dim)
            .transpose(1, 2)
        )
        kv = self.cross_kv_proj(kv_normed).view(b, tokens.shape[1], 2, self.n_heads, self.head_dim)
        k, v = kv.unbind(dim=2)
        k = k.transpose(1, 2)
        v = v.transpose(1, 2)
        attn_out = F.scaled_dot_product_attention(
            q, k, v, attn_mask=token_mask[:, None, None, :],
        )
        attn_out = attn_out.transpose(1, 2).contiguous().view(b, max_a, self.d_model)
        cross_ctx = action_repr + self.cross_out_proj(attn_out)

        cls_expanded = tokens[:, 0:1, :].expand(-1, max_a, -1).to(dtype=action_repr.dtype)
        target_dtype = action_repr.dtype
        fused = torch.cat(
            [
                action_repr,
                primary_ctx.to(dtype=target_dtype),
                secondary_ctx.to(dtype=target_dtype),
                cross_ctx.to(dtype=target_dtype),
                cls_expanded,
            ],
            dim=-1,
        )
        return self.fusion_mlp(fused).squeeze(-1)

    def forward_dense(
        self,
        action_raw: torch.Tensor,
        tokens: torch.Tensor,
        token_mask: torch.Tensor,
        action_mask: torch.Tensor,
        target_entity_idx: torch.Tensor,
        secondary_entity_idx: torch.Tensor,
        multi_ctx: torch.Tensor | None = None,
        has_multi: torch.Tensor | None = None,
    ) -> torch.Tensor:
        """Pure-dense action scoring with optional pre-pooled multi-target override (compile-friendly)."""
        b, max_a, _ = action_raw.shape
        if max_a == 0:
            return torch.empty((b, 0), device=tokens.device, dtype=torch.float32)

        device = tokens.device
        has_primary = (target_entity_idx >= 0) & action_mask
        safe_primary = torch.where(has_primary, target_entity_idx + 1, 0)
        batch_idx = torch.arange(b, device=device).unsqueeze(1).expand(-1, max_a)
        gathered_primary = tokens[batch_idx, safe_primary]
        no_pri = self.no_primary_emb.to(dtype=tokens.dtype).view(1, 1, -1)
        primary_ctx = torch.where(has_primary.unsqueeze(-1), gathered_primary, no_pri)
        if multi_ctx is not None and has_multi is not None:
            primary_ctx = torch.where(
                has_multi.unsqueeze(-1),
                multi_ctx.to(dtype=tokens.dtype),
                primary_ctx,
            )
        return self._score_with_primary(
            action_raw,
            tokens,
            token_mask,
            action_mask,
            primary_ctx,
            secondary_entity_idx,
            batch_idx,
        )

    def forward(
        self,
        action_raw: torch.Tensor,
        tokens: torch.Tensor,
        token_mask: torch.Tensor,
        action_mask: torch.Tensor,
        target_entity_idx: torch.Tensor,
        secondary_entity_idx: torch.Tensor,
        target_entity_offsets: torch.Tensor,
        target_entity_indices: torch.Tensor,
    ) -> torch.Tensor:
        """Score candidate actions by fusing pointer gathers, cross-attention, and ``[CLS]``.

        Args:
            action_raw: ``(B, max_A, 7 * emb_dim + ACTION_SCALAR_DIM)``
            tokens: ``(B, 1 + max_E, d_model)`` post-Transformer tokens (``[CLS]`` at slot 0)
            token_mask: ``(B, 1 + max_E)`` bool (``True`` at slot 0 and valid entities)
            action_mask: ``(B, max_A)`` bool
            target_entity_idx: ``(B, max_A)`` long (``0..E_b-1`` or ``-1``)
            secondary_entity_idx: ``(B, max_A)`` long (``0..E_b-1`` or ``-1``)
            target_entity_offsets: ``(B * (max_A + 1),)`` long CSR offsets
            target_entity_indices: ``(TotalMulti,)`` long flat entity indices
        """
        b, max_a, _ = action_raw.shape
        if max_a == 0:
            return torch.empty((b, 0), device=tokens.device, dtype=torch.float32)

        device = tokens.device

        # Primary pointer: slot 0 is [CLS], so valid entity index e lives at tokens[b, e + 1].
        has_primary = (target_entity_idx >= 0) & action_mask
        safe_primary = torch.where(has_primary, target_entity_idx + 1, 0)
        batch_idx = torch.arange(b, device=device).unsqueeze(1).expand(-1, max_a)
        gathered_primary = tokens[batch_idx, safe_primary]
        no_pri = self.no_primary_emb.to(dtype=tokens.dtype).view(1, 1, -1)
        primary_ctx = torch.where(has_primary.unsqueeze(-1), gathered_primary, no_pri)

        # Multi-target CSR pointer (SubsetConfirm AttackTargets): overrides primary_ctx when non-empty.
        num_multi_targets = _checked_csr_output_size(
            target_entity_offsets,
            int(target_entity_indices.shape[0]),
            b,
            max_a,
            name="action_target_entity_offsets",
        )
        if num_multi_targets > 0:
            multi_mean, e_counts = _pool_masked_csr(
                target_entity_offsets,
                action_mask,
                lambda slot_idx, gather_idx: tokens[
                    torch.div(slot_idx, max_a, rounding_mode="floor"),
                    target_entity_indices[gather_idx] + 1,
                ],
                batch_size=b,
                max_actions=max_a,
                feature_dim=self.d_model,
                dtype=tokens.dtype,
                device=device,
                output_size=num_multi_targets,
            )
            has_multi = (e_counts > 0).view(b, max_a, 1)
            primary_ctx = torch.where(has_multi, multi_mean.view(b, max_a, self.d_model), primary_ctx)

        return self._score_with_primary(
            action_raw,
            tokens,
            token_mask,
            action_mask,
            primary_ctx,
            secondary_entity_idx,
            batch_idx,
        )


class EntityTransformerNetwork(nn.Module):
    """Unified Entity Transformer actor-critic network consuming Encoder v2 observations."""

    def __init__(
        self,
        emb_dim: int = 32,
        d_model: int = 192,
        n_heads: int = 6,
        n_layers: int = 3,
        ffn_mult: int = 4,
        num_value_bins: int = 65,
        value_symlog_max: float = 6.5,
    ) -> None:
        super().__init__()
        if emb_dim <= 0:
            raise ValueError(f"emb_dim must be > 0, got {emb_dim}")
        if d_model <= 0 or n_heads < 1 or d_model % n_heads != 0:
            raise ValueError(f"Invalid d_model={d_model} / n_heads={n_heads}")
        if n_layers < 1 or ffn_mult < 1:
            raise ValueError(f"Invalid n_layers={n_layers} / ffn_mult={ffn_mult}")

        self.emb_dim = emb_dim
        self.d_model = d_model
        self.n_heads = n_heads
        self.n_layers = n_layers
        self.ffn_mult = ffn_mult

        # Shared vocabulary embedding tables (state + entities + actions)
        self.card_emb = nn.Embedding(CARD_VOCAB.size, emb_dim)
        self.unit_emb = nn.Embedding(UNIT_VOCAB.size, emb_dim)
        self.enemy_emb = nn.Embedding(ENEMY_VOCAB.size, emb_dim)
        self.action_type_emb = nn.Embedding(ACTION_TYPE_VOCAB.size, emb_dim)
        self.source_emb = nn.Embedding(SOURCE_VOCAB.size, emb_dim)
        self.mode_emb = nn.Embedding(MODE_VOCAB.size, emb_dim)
        self.terrain_emb = nn.Embedding(TERRAIN_VOCAB.size, emb_dim)
        self.site_emb = nn.Embedding(SITE_VOCAB.size, emb_dim)
        self.skill_emb = nn.Embedding(SKILL_VOCAB.size, emb_dim)
        self.hero_emb = nn.Embedding(HERO_VOCAB_SIZE, emb_dim)

        # Fixed zero row + table offsets for single-kernel unified entity vocab lookup
        # (persistent=False keeps checkpoint state_dict keys 100% unchanged).
        self.register_buffer("_zero_emb", torch.zeros(1, emb_dim), persistent=False)
        self._off_terrain = 1
        self._off_card = self._off_terrain + TERRAIN_VOCAB.size
        self._off_unit = self._off_card + CARD_VOCAB.size
        self._off_skill = self._off_unit + UNIT_VOCAB.size
        self._off_enemy = self._off_skill + SKILL_VOCAB.size
        self._off_hero = self._off_enemy + ENEMY_VOCAB.size
        self._off_site = self._off_hero + HERO_VOCAB_SIZE

        self.entity_type_emb = nn.Embedding(NUM_ENTITY_TYPES_V2, d_model)
        self.cls_type_emb = nn.Parameter(torch.randn(1, 1, d_model) * 0.02)

        self.state_proj = nn.Linear(STATE_SCALAR_DIM_V2 + STATE_ID_COUNT_V2 * emb_dim, d_model)
        self.state_norm = nn.LayerNorm(d_model)

        self.entity_proj = nn.Linear(
            ENTITY_ID_COUNT_V2 * emb_dim + ENTITY_SCALAR_DIM_V2, d_model,
        )
        self.entity_norm = nn.LayerNorm(d_model)

        self.blocks = nn.ModuleList([
            PreLNTransformerBlock(d_model, n_heads, ffn_mult) for _ in range(n_layers)
        ])
        self.final_norm = nn.LayerNorm(d_model)

        self.action_head = PointerActionHead(d_model, n_heads, emb_dim)
        self.value_head = DistributionalValueHead(
            d_model, num_bins=num_value_bins, symlog_max=value_symlog_max,
        )
        # Optional bucket-padding + torch.compile over the pure-tensor backbone & action head.
        # Stored as plain callables (not nn.Modules) so state_dict() keys stay unchanged.
        # Splitting _encode_tokens and _score_actions_dense keeps CSR multi-target pre-pooling
        # outside the compiled graphs so 100% of rollout steps and shuffled PPO minibatches
        # execute through torch.compile (even when multi-target actions are present).
        self._bucket_multiple: int = 0
        self._compiled_encode: Callable[..., tuple[torch.Tensor, torch.Tensor, torch.Tensor]] | None = None
        self._compiled_score: Callable[..., torch.Tensor] | None = None

    def enable_bucket_padding(self, multiple: int = 16) -> None:
        """Enable tail bucket-padding of ``max_entities`` and ``max_actions`` to multiples."""
        if multiple < 0:
            raise ValueError(f"bucket multiple must be >= 0, got {multiple}")
        self._bucket_multiple = int(multiple)

    def enable_compile(
        self,
        *,
        mode: str = "default",
        bucket_multiple: int = 16,
        backend: str = "inductor",
    ) -> None:
        """Compile ``_encode_tokens`` and ``_score_actions_dense`` with ``dynamic=True``."""
        self.enable_bucket_padding(bucket_multiple)
        self._compiled_encode = torch.compile(
            self._encode_tokens,
            mode=mode,
            backend=backend,
            dynamic=True,
        )
        self._compiled_score = torch.compile(
            self._score_actions_dense,
            mode=mode,
            backend=backend,
            dynamic=True,
        )

    def _encode_entity_vocab_ids(
        self,
        entity_types: torch.Tensor,
        entity_ids: torch.Tensor,
        entity_scalars: torch.Tensor,
        entity_mask: torch.Tensor,
    ) -> torch.Tensor:
        """Route each entity's 3-slot ``vocab_ids`` to its exact vocabulary embedding tables."""
        safe_et = torch.where(entity_mask, entity_types, 0)
        safe_ids = torch.where(entity_mask.unsqueeze(-1), entity_ids, 0)
        id0 = safe_ids[..., 0]
        id1 = safe_ids[..., 1]
        id2 = safe_ids[..., 2]

        # Slot 0: Terrain (Hex), Card (Hand/Deck/Discard/PlayAreaCard/CardOffer),
        # Unit (Unit/UnitOffer), Skill (Skill/InteractiveSkill/SkillOffer),
        # Enemy (CombatEnemy/KeptEnemy), Hero (OtherPlayer).
        # ActiveModifier (`safe_et == 5` with `s[1] > 0.5`) stores CARD_VOCAB/SKILL_VOCAB/SITE_VOCAB
        # indices in slot 0 without a source-vocab discriminator; omit slot-0 lookup here because its
        # duration/scope/applies-to/effect are already encoded in `entity_scalars`.
        is_terrain_0 = entity_mask & (safe_et == 0)
        is_card_0 = entity_mask & (
            (safe_et == 2)
            | (safe_et == 3)
            | (safe_et == 4)
            | ((safe_et == 5) & (entity_scalars[..., 0] > 0.5))
            | (
                (safe_et == 8)
                & (
                    (
                        entity_scalars[..., 1]
                        + entity_scalars[..., 2]
                        + entity_scalars[..., 3]
                        + entity_scalars[..., 5]
                    )
                    > 0.5
                )
            )
        )
        is_unit_0 = entity_mask & ((safe_et == 6) | ((safe_et == 8) & (entity_scalars[..., 0] > 0.5)))
        is_skill_0 = entity_mask & (
            (safe_et == 7)
            | ((safe_et == 5) & (entity_scalars[..., 4] > 0.5))
            | ((safe_et == 8) & (entity_scalars[..., 4] > 0.5))
        )
        is_enemy_0 = entity_mask & (
            (safe_et == 9) | ((safe_et == 5) & (entity_scalars[..., 3] > 0.5))
        )
        is_hero_0 = entity_mask & (safe_et == 10)

        # Slot 1: Site (Hex), Card (Unit banner / OtherPlayer tactic).
        is_site_1 = entity_mask & (safe_et == 0)
        is_card_1 = entity_mask & ((safe_et == 6) | (safe_et == 10))

        # Slot 2: Top revealed enemy (Hex).
        is_enemy_2 = entity_mask & (safe_et == 0)

        # Map each entity slot to a single unified embedding table index where row 0 is
        # a fixed zero vector (preserving exact 0.0 masking for inactive/ActiveModifier slots
        # without colliding with learned index-0 <UNK> rows) and all 7 tables keep exact
        # weight sharing and checkpoint keys.
        # Guard against out-of-range vocab IDs crossing into neighboring tables:
        # raise loudly on CPU (single numpy check, zero .item()), and redirect OOB entries
        # past the end of unified_w on GPU so F.embedding triggers its native CUDA bounds
        # assert with zero host-device syncs on valid inputs.
        oob0 = (
            (is_terrain_0 & ((id0 < 0) | (id0 >= TERRAIN_VOCAB.size)))
            | (is_card_0 & ((id0 < 0) | (id0 >= CARD_VOCAB.size)))
            | (is_unit_0 & ((id0 < 0) | (id0 >= UNIT_VOCAB.size)))
            | (is_skill_0 & ((id0 < 0) | (id0 >= SKILL_VOCAB.size)))
            | (is_enemy_0 & ((id0 < 0) | (id0 >= ENEMY_VOCAB.size)))
            | (is_hero_0 & ((id0 < 0) | (id0 >= HERO_VOCAB_SIZE)))
        )
        oob1 = (
            (is_site_1 & ((id1 < 0) | (id1 >= SITE_VOCAB.size)))
            | (is_card_1 & ((id1 < 0) | (id1 >= CARD_VOCAB.size)))
        )
        oob2 = is_enemy_2 & ((id2 < 0) | (id2 >= ENEMY_VOCAB.size))
        if id0.device.type == "cpu" and not torch.compiler.is_compiling():
            if bool((oob0 | oob1 | oob2).detach().numpy().any()):
                raise IndexError("Entity vocab ID out of range for its assigned embedding table")

        uid0 = torch.zeros_like(id0)
        uid0 = torch.where(is_terrain_0, id0 + self._off_terrain, uid0)
        uid0 = torch.where(is_card_0, id0 + self._off_card, uid0)
        uid0 = torch.where(is_unit_0, id0 + self._off_unit, uid0)
        uid0 = torch.where(is_skill_0, id0 + self._off_skill, uid0)
        uid0 = torch.where(is_enemy_0, id0 + self._off_enemy, uid0)
        uid0 = torch.where(is_hero_0, id0 + self._off_hero, uid0)

        uid1 = torch.zeros_like(id1)
        uid1 = torch.where(is_site_1, id1 + self._off_site, uid1)
        uid1 = torch.where(is_card_1, id1 + self._off_card, uid1)

        uid2 = torch.where(is_enemy_2, id2 + self._off_enemy, 0)

        unified_w = torch.cat(
            [
                self._zero_emb.to(dtype=self.card_emb.weight.dtype),
                self.terrain_emb.weight,
                self.card_emb.weight,
                self.unit_emb.weight,
                self.skill_emb.weight,
                self.enemy_emb.weight,
                self.hero_emb.weight,
                self.site_emb.weight,
            ],
            dim=0,
        )
        oob_idx = unified_w.shape[0]
        uid0 = torch.where(oob0, oob_idx, uid0)
        uid1 = torch.where(oob1, oob_idx, uid1)
        uid2 = torch.where(oob2, oob_idx, uid2)
        unified_ids = torch.stack([uid0, uid1, uid2], dim=-1)  # (B, max_E, 3)
        return F.embedding(unified_ids, unified_w).flatten(-2)

    def _encode_tokens(
        self,
        state_scalars_t: torch.Tensor,
        state_ids_t: torch.Tensor,
        entity_types_t: torch.Tensor,
        entity_ids_t: torch.Tensor,
        entity_scalars_t: torch.Tensor,
        entity_counts_t: torch.Tensor,
    ) -> tuple[torch.Tensor, torch.Tensor, torch.Tensor]:
        """Pure-tensor state + entity Transformer backbone returning ``(tokens, token_mask, value_logits)``."""
        b = state_scalars_t.shape[0]
        max_e = entity_types_t.shape[1]
        device = state_scalars_t.device

        # [CLS] token at slot 0: state_scalars + [mode, terrain, site_type, hero, active_tactic].
        cls_cat = torch.cat(
            [
                state_scalars_t,
                self.mode_emb(state_ids_t[:, 0]),
                self.terrain_emb(state_ids_t[:, 1]),
                self.site_emb(state_ids_t[:, 2]),
                self.hero_emb(state_ids_t[:, 3]),
                self.card_emb(state_ids_t[:, 4]),
            ],
            dim=-1,
        )
        cls_token = self.state_norm(
            self.state_proj(cls_cat) + self.cls_type_emb.squeeze(0),
        ).unsqueeze(1)  # (B, 1, d_model)

        # Unified entity tokens at slots 1..1+max_E.
        entity_mask = torch.arange(max_e, device=device).unsqueeze(0) < entity_counts_t.unsqueeze(1)
        safe_et = torch.where(entity_mask, entity_types_t, 0)
        entity_vocab_embs = self._encode_entity_vocab_ids(
            entity_types_t, entity_ids_t, entity_scalars_t, entity_mask,
        )
        entity_in = torch.cat([entity_vocab_embs, entity_scalars_t], dim=-1)
        entity_tokens = self.entity_norm(self.entity_proj(entity_in) + self.entity_type_emb(safe_et))
        entity_tokens = entity_tokens * entity_mask.unsqueeze(-1).to(entity_tokens.dtype)

        tokens = torch.cat([cls_token, entity_tokens], dim=1)  # (B, 1 + max_E, d_model)
        token_mask = torch.cat(
            [torch.ones((b, 1), dtype=torch.bool, device=device), entity_mask], dim=1,
        )
        attn_mask = token_mask[:, None, None, :]  # (B, 1, 1, 1 + max_E), True = ATTEND

        for block in self.blocks:
            tokens = block(tokens, attn_mask)
        tokens = self.final_norm(tokens)
        tokens = tokens * token_mask.unsqueeze(-1).to(tokens.dtype)

        value_logits = self.value_head(tokens[:, 0, :])
        return tokens, token_mask, value_logits

    def _build_action_raw(
        self,
        flat_ids: torch.Tensor,
        flat_targets: torch.Tensor,
        flat_scalars: torch.Tensor,
        b: int,
        max_m: int,
    ) -> torch.Tensor:
        return torch.cat(
            [
                self.action_type_emb(flat_ids[:, 0]),
                self.source_emb(flat_ids[:, 1]),
                self.card_emb(flat_ids[:, 2]),
                self.unit_emb(flat_ids[:, 3]),
                self.enemy_emb(flat_ids[:, 4]),
                self.skill_emb(flat_ids[:, 5]),
                flat_targets,
                flat_scalars,
            ],
            dim=-1,
        ).view(b, max_m, -1)

    @staticmethod
    def _mark_dynamic_dims(tensor: torch.Tensor, dims: tuple[int, ...]) -> None:
        mark_fn = getattr(torch._dynamo, "maybe_mark_dynamic", None)
        if mark_fn is None:
            return
        for dim in dims:
            if tensor.shape[dim] > 1:
                mark_fn(tensor, dim)

    def _score_actions_dense(
        self,
        tokens: torch.Tensor,
        token_mask: torch.Tensor,
        action_ids_3d: torch.Tensor,
        action_scalars_3d: torch.Tensor,
        ac_t: torch.Tensor,
        target_entity_idx: torch.Tensor,
        secondary_entity_idx: torch.Tensor,
        flat_targets: torch.Tensor,
        multi_ctx: torch.Tensor,
        has_multi_mask: torch.Tensor,
    ) -> torch.Tensor:
        """Pure-tensor action scoring core (accepts pre-pooled multi-target CSR context)."""
        b, max_m, _ = action_ids_3d.shape
        device = tokens.device
        action_mask = torch.arange(max_m, device=device).unsqueeze(0) < ac_t.unsqueeze(1)
        flat_ids = action_ids_3d.reshape(b * max_m, ACTION_ID_COUNT)
        flat_scalars = action_scalars_3d.reshape(b * max_m, ACTION_SCALAR_DIM)
        action_raw = self._build_action_raw(flat_ids, flat_targets, flat_scalars, b, max_m)
        logits = self.action_head.forward_dense(
            action_raw=action_raw,
            tokens=tokens,
            token_mask=token_mask,
            action_mask=action_mask,
            target_entity_idx=target_entity_idx,
            secondary_entity_idx=secondary_entity_idx,
            multi_ctx=multi_ctx,
            has_multi=has_multi_mask,
        )
        return logits.float().masked_fill(~action_mask, float("-inf"))

    def forward_batch_raw(
        self,
        batch_dict: dict[str, Any],
        device: torch.device,
    ) -> tuple[torch.Tensor, torch.Tensor]:
        """Batched forward pass returning ``(action_logits, value_logits)`` in float32.

        Graph-break-free (zero ``.item()`` calls). Invalid action slots are masked to ``-inf``.
        """
        ac_t = _to_long_tensor(batch_dict["action_counts"], device)
        b = int(ac_t.shape[0])

        state_scalars_t = _to_float_tensor(batch_dict["state_scalars"], device)
        state_ids_t = _to_long_tensor(batch_dict["state_ids"], device)
        entity_types_t = _to_long_tensor(batch_dict["entity_types"], device)
        entity_ids_t = _to_long_tensor(batch_dict["entity_ids"], device)
        entity_scalars_t = _to_float_tensor(batch_dict["entity_scalars"], device)
        entity_counts_t = _to_long_tensor(batch_dict["entity_counts"], device)
        max_e = int(batch_dict.get("max_entities", entity_types_t.shape[1]))

        if "max_actions" in batch_dict:
            max_m = int(batch_dict["max_actions"])
        else:
            action_ids_tmp = _to_long_tensor(batch_dict["action_ids"], device)
            max_m = int(action_ids_tmp.shape[0]) // b if b > 0 else 0

        if self._bucket_multiple > 1 and b > 0:
            bucket_e = _bucket_pad_size(max_e, self._bucket_multiple)
            pad_e = bucket_e - max_e
            if pad_e > 0:
                entity_types_t = F.pad(entity_types_t, (0, pad_e), value=0)
                entity_ids_t = F.pad(entity_ids_t, (0, 0, 0, pad_e), value=0)
                entity_scalars_t = F.pad(entity_scalars_t, (0, 0, 0, pad_e), value=0.0)

        if self._compiled_encode is not None and b > 0:
            self._mark_dynamic_dims(state_scalars_t, (0,))
            self._mark_dynamic_dims(state_ids_t, (0,))
            self._mark_dynamic_dims(entity_types_t, (0, 1))
            self._mark_dynamic_dims(entity_ids_t, (0, 1))
            self._mark_dynamic_dims(entity_scalars_t, (0, 1))
            self._mark_dynamic_dims(entity_counts_t, (0,))
            encode_fn = self._compiled_encode
        else:
            encode_fn = self._encode_tokens

        tokens, token_mask, value_logits = encode_fn(
            state_scalars_t,
            state_ids_t,
            entity_types_t,
            entity_ids_t,
            entity_scalars_t,
            entity_counts_t,
        )

        if max_m == 0:
            return (
                torch.empty((b, 0), device=device, dtype=torch.float32),
                value_logits.float(),
            )

        action_ids_3d = _to_long_tensor(batch_dict["action_ids"], device).reshape(
            b, max_m, ACTION_ID_COUNT,
        )
        action_scalars_3d = _to_float_tensor(batch_dict["action_scalars"], device).reshape(
            b, max_m, ACTION_SCALAR_DIM,
        )
        target_entity_idx = _to_long_tensor(
            batch_dict["action_target_entity_idx"], device,
        ).reshape(b, max_m)
        secondary_entity_idx = _to_long_tensor(
            batch_dict["action_secondary_entity_idx"], device,
        ).reshape(b, max_m)

        raw_target_offsets = batch_dict["action_target_offsets"]
        target_ids_t = _to_long_tensor(batch_dict["action_target_ids"], device)
        num_vocab_targets = _checked_csr_output_size(
            raw_target_offsets,
            int(target_ids_t.shape[0]),
            b,
            max_m,
            name="action_target_offsets",
        )
        raw_entity_offsets = batch_dict["action_target_entity_offsets"]
        target_entity_indices = _to_long_tensor(
            batch_dict["action_target_entity_indices"], device,
        )
        num_multi_targets = _checked_csr_output_size(
            raw_entity_offsets,
            int(target_entity_indices.shape[0]),
            b,
            max_m,
            name="action_target_entity_offsets",
        )

        # Pre-pool sparse CSR multi-target entries outside the compiled graph so 100% of
        # rollout steps and shuffled PPO minibatches run through _compiled_score.
        unpadded_action_mask = (
            torch.arange(max_m, device=device).unsqueeze(0) < ac_t.unsqueeze(1)
            if (num_vocab_targets > 0 or num_multi_targets > 0)
            else None
        )
        if num_vocab_targets > 0:
            assert unpadded_action_mask is not None
            offsets_t = _to_long_tensor(raw_target_offsets, device)
            flat_targets, _ = _pool_masked_csr(
                offsets_t,
                unpadded_action_mask,
                lambda _slot_idx, gather_idx: self.enemy_emb(target_ids_t[gather_idx]),
                batch_size=b,
                max_actions=max_m,
                feature_dim=self.emb_dim,
                dtype=self.enemy_emb.weight.dtype,
                device=device,
                output_size=num_vocab_targets,
            )
        else:
            flat_targets = torch.zeros(
                b * max_m, self.emb_dim, device=device, dtype=self.enemy_emb.weight.dtype,
            )

        if num_multi_targets > 0:
            assert unpadded_action_mask is not None
            entity_offsets_t = _to_long_tensor(raw_entity_offsets, device)
            flat_multi, e_counts = _pool_masked_csr(
                entity_offsets_t,
                unpadded_action_mask,
                lambda slot_idx, gather_idx: tokens[
                    torch.div(slot_idx, max_m, rounding_mode="floor"),
                    target_entity_indices[gather_idx] + 1,
                ],
                batch_size=b,
                max_actions=max_m,
                feature_dim=tokens.shape[-1],
                dtype=tokens.dtype,
                device=device,
                output_size=num_multi_targets,
            )
            multi_ctx = flat_multi.view(b, max_m, tokens.shape[-1])
            has_multi_mask = (e_counts > 0).view(b, max_m)
        else:
            multi_ctx = torch.zeros(
                b, max_m, tokens.shape[-1], device=device, dtype=tokens.dtype,
            )
            has_multi_mask = torch.zeros(b, max_m, device=device, dtype=torch.bool)

        pad_m = 0
        if self._bucket_multiple > 1 and b > 0:
            bucket_m = _bucket_pad_size(max_m, self._bucket_multiple)
            pad_m = bucket_m - max_m
            if pad_m > 0:
                action_ids_3d = F.pad(action_ids_3d, (0, 0, 0, pad_m), value=0)
                action_scalars_3d = F.pad(action_scalars_3d, (0, 0, 0, pad_m), value=0.0)
                target_entity_idx = F.pad(target_entity_idx, (0, pad_m), value=-1)
                secondary_entity_idx = F.pad(secondary_entity_idx, (0, pad_m), value=-1)
                flat_targets = F.pad(
                    flat_targets.view(b, max_m, self.emb_dim),
                    (0, 0, 0, pad_m),
                    value=0.0,
                ).reshape(b * bucket_m, self.emb_dim)
                multi_ctx = F.pad(multi_ctx, (0, 0, 0, pad_m), value=0.0)
                has_multi_mask = F.pad(has_multi_mask, (0, pad_m), value=False)

        if self._compiled_score is not None and b > 0:
            self._mark_dynamic_dims(tokens, (0, 1))
            self._mark_dynamic_dims(token_mask, (0, 1))
            self._mark_dynamic_dims(action_ids_3d, (0, 1))
            self._mark_dynamic_dims(action_scalars_3d, (0, 1))
            self._mark_dynamic_dims(ac_t, (0,))
            self._mark_dynamic_dims(target_entity_idx, (0, 1))
            self._mark_dynamic_dims(secondary_entity_idx, (0, 1))
            self._mark_dynamic_dims(flat_targets, (0,))
            self._mark_dynamic_dims(multi_ctx, (0, 1))
            self._mark_dynamic_dims(has_multi_mask, (0, 1))
            score_fn = self._compiled_score
        else:
            score_fn = self._score_actions_dense

        logits = score_fn(
            tokens,
            token_mask,
            action_ids_3d,
            action_scalars_3d,
            ac_t,
            target_entity_idx,
            secondary_entity_idx,
            flat_targets,
            multi_ctx,
            has_multi_mask,
        )
        if pad_m > 0:
            logits = logits[:, :max_m]
        return logits, value_logits.float()

    def forward_batch(
        self,
        batch_dict: dict[str, Any],
        device: torch.device,
    ) -> tuple[torch.Tensor, torch.Tensor]:
        """Batched forward pass returning ``(action_logits, expected_values)`` in float32."""
        logits, value_logits = self.forward_batch_raw(batch_dict, device)
        return logits, self.value_head.expected_value(value_logits)

    def forward_raw(
        self,
        step: Any,
        device: torch.device,
    ) -> tuple[torch.Tensor, torch.Tensor]:
        """Single-step forward pass returning ``(logits: (N,), value_logits: (num_bins,))``."""
        batch_dict = encoded_step_to_batch_dict(step)
        logits_b, value_logits_b = self.forward_batch_raw(batch_dict, device)
        return logits_b.squeeze(0), value_logits_b.squeeze(0)

    def forward(
        self,
        step: Any,
        device: torch.device,
    ) -> tuple[torch.Tensor, torch.Tensor]:
        """Single-step forward pass returning ``(logits: (N,), expected_value: scalar)``."""
        logits, value_logits = self.forward_raw(step, device)
        return logits, self.value_head.expected_value(value_logits)

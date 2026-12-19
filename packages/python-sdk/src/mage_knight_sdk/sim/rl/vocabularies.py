"""Entity vocabularies for RL embedding layers.

Each Vocabulary maps known string IDs to integer indices.
Index 0 is always reserved for unknown/unseen values (<UNK>).

All 9 vocabularies are loaded eagerly at import time from
``mk_python.get_vocabularies()`` so Rust (``mk-data``, ``mk-types``, and
``mk-features``) is the single source of truth.
"""

from __future__ import annotations

from dataclasses import dataclass

_EXPECTED_VOCAB_NAMES: tuple[str, ...] = (
    "card",
    "unit",
    "enemy",
    "action_type",
    "mode",
    "source",
    "site",
    "terrain",
    "skill",
)


@dataclass(frozen=True)
class Vocabulary:
    """Maps string IDs → integer indices for nn.Embedding lookups."""

    name: str
    _str_to_idx: dict[str, int]
    _idx_to_str: tuple[str, ...]
    size: int  # len(values) + 1 for <UNK> at index 0

    def encode(self, value: str) -> int:
        """Return the integer index for *value*, or 0 (<UNK>) if unknown."""
        return self._str_to_idx.get(value, 0)

    def decode(self, index: int) -> str | None:
        """Return the value at *index*, or None for <UNK> and invalid indices."""
        if index <= 0 or index >= self.size:
            return None
        return self._idx_to_str[index - 1]

    def __contains__(self, value: str) -> bool:
        return value in self._str_to_idx


def _build_vocab(name: str, values: tuple[str, ...]) -> Vocabulary:
    """Build a Vocabulary from a tuple of known string values.

    IDs are assigned by **sorted** order (alphabetical) to match the Rust
    encoder which uses binary search on the sorted list.
    """
    sorted_values = sorted(values)
    mapping = {v: i + 1 for i, v in enumerate(sorted_values)}
    return Vocabulary(
        name=name,
        _str_to_idx=mapping,
        _idx_to_str=tuple(sorted_values),
        size=len(values) + 1,
    )


def _from_ordered_values(name: str, values: list[str] | tuple[str, ...]) -> Vocabulary:
    """Build a Vocabulary preserving Rust's exact index order (position + 1; 0 = <UNK>)."""
    ordered = tuple(values)
    mapping = {v: i + 1 for i, v in enumerate(ordered)}
    if len(mapping) != len(ordered):
        raise ValueError(f"Vocabulary '{name}' returned duplicate entries from mk_python")
    return Vocabulary(
        name=name,
        _str_to_idx=mapping,
        _idx_to_str=ordered,
        size=len(ordered) + 1,
    )


def _load_native_vocabularies() -> dict[str, Vocabulary]:
    try:
        import mk_python
    except ImportError as exc:
        raise ImportError(
            "mk_python native extension is required to load RL vocabularies. "
            "Build it from the repository root with: cd packages/engine-rs && maturin develop --release"
        ) from exc

    get_vocabularies = getattr(mk_python, "get_vocabularies", None)
    if not callable(get_vocabularies):
        raise ImportError(
            "Installed mk_python native extension is missing get_vocabularies(). "
            "Rebuild it from the repository root with: cd packages/engine-rs && maturin develop --release"
        )

    raw_vocabs = get_vocabularies()
    missing = [name for name in _EXPECTED_VOCAB_NAMES if name not in raw_vocabs]
    if missing:
        raise KeyError(
            f"mk_python.get_vocabularies() is missing expected vocabularies: {missing}"
        )

    return {
        name: _from_ordered_values(name, raw_vocabs[name])
        for name in _EXPECTED_VOCAB_NAMES
    }


_VOCABS: dict[str, Vocabulary] = _load_native_vocabularies()

CARD_VOCAB: Vocabulary = _VOCABS["card"]
UNIT_VOCAB: Vocabulary = _VOCABS["unit"]
ENEMY_VOCAB: Vocabulary = _VOCABS["enemy"]
ACTION_TYPE_VOCAB: Vocabulary = _VOCABS["action_type"]
MODE_VOCAB: Vocabulary = _VOCABS["mode"]
SOURCE_VOCAB: Vocabulary = _VOCABS["source"]
SITE_VOCAB: Vocabulary = _VOCABS["site"]
TERRAIN_VOCAB: Vocabulary = _VOCABS["terrain"]
SKILL_VOCAB: Vocabulary = _VOCABS["skill"]

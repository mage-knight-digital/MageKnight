"""Build NDJSON + line index from a large actionTrace JSON for fast slice access."""

from __future__ import annotations

import json
import os
import re
import tempfile
from pathlib import Path
from typing import Any

from mage_knight_sdk.sim.reporting import REPLAY_ARTIFACT_VERSION

INDEX_STEP = 10_000  # record byte offset every N lines
_WIRE_ACTION_VARIANT_RE = re.compile(r"^[A-Z][A-Za-z0-9]*$")


def read_artifact_version(json_path: Path) -> int | None:
    """Stream top-level artifact_version from a JSON artifact without loading messageLog."""
    import ijson

    try:
        with open(json_path, "rb") as f_in:
            depth = 0
            for prefix, event, value in ijson.parse(f_in, use_float=True):
                if event == "start_map" or event == "start_array":
                    depth += 1
                    continue
                if event == "end_map" or event == "end_array":
                    depth -= 1
                    continue
                if depth == 1 and prefix == "artifact_version":
                    return value if type(value) is int else None
    except (OSError, ijson.JSONError):
        return None
    return None


def validate_artifact_version(json_path: Path) -> None:
    """Raise ValueError unless json_path declares top-level artifact_version == 2."""
    version = read_artifact_version(json_path)
    if version != REPLAY_ARTIFACT_VERSION:
        raise ValueError(
            f"Unsupported replay artifact version {version!r} in {json_path} "
            f"(expected {REPLAY_ARTIFACT_VERSION}). "
            "Regenerate with: mk-cli --replay <file> --to-artifact <output.json>"
        )


def _format_action_field(value: Any) -> str:
    if isinstance(value, (dict, list)):
        return json.dumps(value, sort_keys=True)
    return str(value)


def summarize_legal_action(action: Any) -> dict[str, str]:
    """Summarize an externally-tagged wire LegalAction into {"type", "detail"?}.

    Rejects legacy Rust Debug strings and malformed values with ValueError.
    """
    if isinstance(action, str):
        if _WIRE_ACTION_VARIANT_RE.match(action):
            return {"type": action}
        raise ValueError(
            f"Unsupported legacy/debug-string legal action {action!r}. "
            f"Expected artifact_version {REPLAY_ARTIFACT_VERSION} wire LegalAction JSON."
        )
    if isinstance(action, dict) and len(action) == 1:
        variant, fields = next(iter(action.items()))
        if (
            isinstance(variant, str)
            and _WIRE_ACTION_VARIANT_RE.match(variant)
            and isinstance(fields, dict)
        ):
            if fields:
                detail = ", ".join(
                    f"{k}={_format_action_field(v)}" for k, v in fields.items()
                )
                return {"type": variant, "detail": detail}
            return {"type": variant}
    raise ValueError(
        f"Malformed legal action {action!r}. "
        f"Expected artifact_version {REPLAY_ARTIFACT_VERSION} wire LegalAction JSON."
    )


def validate_frame_actions(payload: dict[str, Any], policy_info: Any) -> None:
    """Validate optional wire LegalAction fields on a messageLog state_update frame."""
    chosen_action = payload.get("chosen_action")
    if chosen_action is not None:
        summarize_legal_action(chosen_action)
    legal_actions = payload.get("legal_actions")
    if legal_actions is not None:
        if not isinstance(legal_actions, list):
            raise ValueError("Malformed payload.legal_actions: expected a list")
        for action in legal_actions:
            summarize_legal_action(action)
    if policy_info is not None:
        if not isinstance(policy_info, dict):
            raise ValueError("Malformed policy_info: expected an object")
        pi_chosen = policy_info.get("chosen_action")
        if pi_chosen is not None:
            summarize_legal_action(pi_chosen)
        pi_actions = policy_info.get("actions")
        if pi_actions is not None:
            if not isinstance(pi_actions, list):
                raise ValueError("Malformed policy_info.actions: expected a list")
            for item in pi_actions:
                if not isinstance(item, dict) or "action" not in item:
                    raise ValueError("Malformed policy_info.actions entry")
                summarize_legal_action(item["action"])


def create_temp_sibling(target: Path) -> Path:
    """Create a sibling temporary file in target's directory for atomic replacement."""
    target.parent.mkdir(parents=True, exist_ok=True)
    fd, tmp_name = tempfile.mkstemp(
        dir=target.parent,
        prefix=f".{target.name}.",
        suffix=".tmp",
    )
    os.close(fd)
    return Path(tmp_name)


def cleanup_temp_paths(*paths: Path | None) -> None:
    """Remove any remaining temporary files without raising on missing/locked files."""
    for path in paths:
        if path is not None and path.exists():
            try:
                path.unlink(missing_ok=True)
            except OSError:
                pass


def publish_data_and_index(
    tmp_data: Path | None,
    data_path: Path,
    tmp_index: Path,
    index_path: Path,
) -> None:
    """Atomically replace data_path and index_path, unlinking stale index first."""
    if index_path.exists():
        index_path.unlink(missing_ok=True)
    if tmp_data is not None:
        os.replace(tmp_data, data_path)
    elif data_path.exists():
        data_path.unlink(missing_ok=True)
    os.replace(tmp_index, index_path)


def build_ndjson_and_index(json_path: Path, ndjson_path: Path, index_path: Path) -> int:
    """Stream-parse json_path's actionTrace, write NDJSON and index. Returns total count."""
    import ijson

    validate_artifact_version(json_path)

    count = 0
    index_entries: list[tuple[int, int]] = []
    tmp_ndjson = create_temp_sibling(ndjson_path)
    tmp_index: Path | None = None

    try:
        with open(json_path, "rb") as f_in, open(tmp_ndjson, "w", encoding="utf-8") as f_out:
            for item in ijson.items(f_in, "actionTrace.item", use_float=True):
                if isinstance(item, dict) and "action" in item:
                    item = {**item, "action": summarize_legal_action(item["action"])}
                if count % INDEX_STEP == 0:
                    index_entries.append((count, f_out.tell()))
                f_out.write(json.dumps(item, sort_keys=True) + "\n")
                count += 1

        tmp_index = create_temp_sibling(index_path)
        with open(tmp_index, "w", encoding="utf-8") as f:
            for line_no, offset in index_entries:
                f.write(f"{line_no}\t{offset}\n")
            f.write(f"total\t{count}\n")

        publish_data_and_index(tmp_ndjson, ndjson_path, tmp_index, index_path)
    finally:
        cleanup_temp_paths(tmp_ndjson, tmp_index)

    return count


def load_index(index_path: Path) -> list[tuple[int, int]]:
    """Load (line_no, byte_offset) pairs from index file (excludes 'total' line)."""
    out: list[tuple[int, int]] = []
    with open(index_path, encoding="utf-8") as f:
        for line in f:
            line = line.strip()
            if not line:
                continue
            a, b = line.split("\t", 1)
            if a == "total":
                continue
            out.append((int(a), int(b)))
    return out


def read_slice(
    ndjson_path: Path, index_path: Path, offset: int, limit: int
) -> list[dict]:
    """Read entries [offset, offset+limit) from NDJSON using the index."""
    index = load_index(index_path)
    if not index:
        return _read_slice_no_index(ndjson_path, offset, limit)

    # Find largest index entry <= offset
    start_line = 0
    start_byte = 0
    for line_no, byte_offset in index:
        if line_no <= offset:
            start_line = line_no
            start_byte = byte_offset
        else:
            break

    result: list[dict] = []
    to_skip = offset - start_line
    to_take = limit

    with open(ndjson_path, "r", encoding="utf-8") as f:
        f.seek(start_byte)
        for line in f:
            if to_skip > 0:
                to_skip -= 1
                continue
            if to_take <= 0:
                break
            line = line.strip()
            if not line:
                continue
            result.append(json.loads(line))
            to_take -= 1

    return result


def _read_slice_no_index(ndjson_path: Path, offset: int, limit: int) -> list[dict]:
    """Fallback when no index: read from start and skip."""
    result: list[dict] = []
    with open(ndjson_path, "r", encoding="utf-8") as f:
        for i, line in enumerate(f):
            if i < offset:
                continue
            if len(result) >= limit:
                break
            line = line.strip()
            if not line:
                continue
            result.append(json.loads(line))
    return result


def build_ndjson_from_message_log(
    json_path: Path, ndjson_path: Path, index_path: Path,
) -> int:
    """Build NDJSON index from an artifact's messageLog (no actionTrace).

    Streams messageLog, skips the initial frame (first state_update), and
    summarises each subsequent message's chosen_action (or events when absent,
    e.g. oracle frames) into one NDJSON line per step. Returns total step count.
    """
    import ijson

    validate_artifact_version(json_path)

    count = 0
    index_entries: list[tuple[int, int]] = []
    first_skipped = False
    tmp_ndjson = create_temp_sibling(ndjson_path)
    tmp_index: Path | None = None

    try:
        with open(json_path, "rb") as f_in, open(tmp_ndjson, "w", encoding="utf-8") as f_out:
            for msg in ijson.items(f_in, "messageLog.item", use_float=True):
                if msg.get("message_type") != "state_update":
                    continue
                payload = msg.get("payload") or {}
                policy_info = msg.get("policy_info")
                validate_frame_actions(payload, policy_info)

                # Skip the initial frame (first state_update is the starting state)
                if not first_skipped:
                    first_skipped = True
                    continue

                chosen_action = payload.get("chosen_action")
                if chosen_action is None and isinstance(policy_info, dict):
                    chosen_action = policy_info.get("chosen_action")
                if chosen_action is not None:
                    summary = summarize_legal_action(chosen_action)
                else:
                    events = payload.get("events") or []
                    summary = _summarize_events(events)

                entry = {
                    "step": count,
                    "player_id": msg.get("player_id", "player_0"),
                    "action": summary,
                    "source": "replay",
                }

                if count % INDEX_STEP == 0:
                    index_entries.append((count, f_out.tell()))
                f_out.write(json.dumps(entry, sort_keys=True) + "\n")
                count += 1

        tmp_index = create_temp_sibling(index_path)
        with open(tmp_index, "w", encoding="utf-8") as f:
            for line_no, offset in index_entries:
                f.write(f"{line_no}\t{offset}\n")
            f.write(f"total\t{count}\n")

        publish_data_and_index(tmp_ndjson, ndjson_path, tmp_index, index_path)
    finally:
        cleanup_temp_paths(tmp_ndjson, tmp_index)

    return count


# Priority order for picking the most informative event from a step's event list.
_EVENT_PRIORITY: dict[str, int] = {
    "attackResolved": 1,
    "blockDeclared": 2,
    "damageAssigned": 3,
    "cardPlayed": 4,
    "unitActivated": 5,
    "skillUsed": 6,
    "playerMoved": 7,
    "tacticSelected": 8,
    "tileExplored": 9,
    "siteInteractionCompleted": 10,
    "siteEntered": 11,
    "siteInteractionStarted": 12,
    "siteConquered": 13,
    "rewardSelected": 14,
    "combatStarted": 15,
    "enemyDefeated": 16,
    "unitRecruited": 17,
    "skillGained": 18,
    "cardGained": 19,
    "levelUp": 20,
    "fameGained": 21,
    "crystalGained": 22,
    "woundTaken": 23,
    "unitWounded": 24,
    "unitDestroyed": 25,
    "reputationChanged": 26,
    "combatEnded": 27,
    "combatPhaseEnded": 28,
    "combatPhaseChanged": 29,
    "choiceResolved": 30,
    "rested": 31,
    "restCompleted": 32,
    "subsetSelectionStarted": 33,
    "subsetSelectionConfirmed": 34,
    "interactiveSkillReturned": 35,
    "turnStarted": 36,
    "turnEnded": 37,
    "roundEnded": 38,
    "actionTaken": 39,
    "undone": 40,
    "gameStarted": 41,
    "gameEnded": 42,
}


def _format_id(value: str) -> str:
    """Turn a snake_case/kebab-case identifier into Title Case."""
    return value.replace("_", " ").replace("-", " ").title()


def _format_combat_phase(phase: str) -> str:
    """Format Rust serde CombatPhase (snake_case or PascalCase) for display."""
    mapping = {
        "ranged_siege": "Ranged & Siege",
        "RangedSiege": "Ranged & Siege",
        "block": "Block",
        "Block": "Block",
        "assign_damage": "Assign Damage",
        "AssignDamage": "Assign Damage",
        "attack": "Attack",
        "Attack": "Attack",
    }
    return mapping.get(phase, _format_id(phase))


def _summarize_events(events: list[dict]) -> dict:
    """Pick the most informative event and map it to the shape formatAction() expects.

    Note: event type tags are camelCase (serde rename_all), but struct field names
    are snake_case (Rust default serde).
    """
    if not events:
        return {"type": "unknown"}

    # Sort by priority (lowest = most informative), pick first
    best = min(events, key=lambda e: _EVENT_PRIORITY.get(e.get("type", ""), 99))
    etype = best.get("type", "unknown")

    summary: dict = {"type": etype}

    if etype == "cardPlayed":
        card_id = best.get("card_id")
        mode = best.get("mode")
        effect_desc = best.get("effect_description")
        mana_color = best.get("mana_color")
        if card_id:
            summary["cardId"] = card_id
        if mode is not None:
            summary["as"] = mode
        if effect_desc:
            summary["effectDescription"] = effect_desc
        if mana_color:
            summary["manaColor"] = mana_color
        card_label = _format_id(card_id) if card_id else "Card"
        if isinstance(mode, dict) and "sideways" in mode:
            sideways_as = str(mode["sideways"])
            desc_part = effect_desc or f"{_format_id(sideways_as)} 1"
            summary["description"] = f"Played {card_label} → {desc_part}"
        elif mode == "powered":
            color_note = f" (powered by {_format_id(str(mana_color))})" if mana_color else " (powered)"
            eff_note = f" — {effect_desc}" if effect_desc else ""
            summary["description"] = f"Played {card_label}{color_note}{eff_note}"
        else:
            eff_note = f" — {effect_desc}" if effect_desc else ""
            summary["description"] = f"Played {card_label}{eff_note}"
    elif etype == "tacticSelected":
        if best.get("tactic_id"):
            summary["tacticId"] = best["tactic_id"]
            summary["description"] = f"Selected tactic: {_format_id(best['tactic_id'])}"
    elif etype == "playerMoved":
        if best.get("to"):
            summary["target"] = best["to"]
            to = best["to"]
            if isinstance(to, dict) and "q" in to and "r" in to:
                summary["description"] = f"Moved to ({to['q']}, {to['r']})"
    elif etype == "enemyDefeated":
        enemy_id = best.get("enemy_id")
        if enemy_id:
            summary["target"] = enemy_id
        fame = best.get("fame_gained")
        fame_note = f" (+{fame} fame)" if fame else ""
        enemy_label = _format_id(enemy_id) if enemy_id else "Enemy"
        summary["description"] = f"Defeated {enemy_label}{fame_note}"
    elif etype == "tileExplored":
        if best.get("direction"):
            summary["target"] = best["direction"]
        elif best.get("tile_id"):
            summary["target"] = best["tile_id"]
        elif best.get("center"):
            summary["target"] = best["center"]
        tile_id = best.get("tile_id")
        summary["description"] = (
            f"Explored {_format_id(tile_id)}" if tile_id else "Explored new territory"
        )
    elif etype == "fameGained":
        if best.get("amount"):
            summary["target"] = f"+{best['amount']}"
            summary["description"] = f"+{best['amount']} fame"
    elif etype == "levelUp":
        if best.get("new_level"):
            summary["target"] = f"level {best['new_level']}"
            summary["description"] = f"Reached level {best['new_level']}"
    elif etype == "choiceResolved":
        if best.get("choice_index") is not None:
            summary["decision"] = best["choice_index"]
        chosen_desc = best.get("chosen_description")
        src_id = best.get("card_id") or best.get("skill_id")
        src_note = f" ({_format_id(src_id)})" if src_id else ""
        if chosen_desc:
            summary["description"] = f"Chose: {chosen_desc}{src_note}"
        else:
            summary["description"] = f"Choice #{best.get('choice_index', '?')}{src_note}"
    elif etype == "blockDeclared":
        enemy_id = best.get("enemy_id")
        if enemy_id:
            summary["target"] = enemy_id
        enemy_label = _format_id(enemy_id) if enemy_id else "enemy"
        used = best.get("block_used")
        req = best.get("required_block")
        success = best.get("success")
        fully = best.get("enemy_fully_blocked")
        if success and fully:
            summary["description"] = f"Blocked {enemy_label} ({used}/{req} block — fully blocked)"
        elif success:
            atk_num = (best.get("attack_index") or 0) + 1
            summary["description"] = f"Blocked {enemy_label} attack {atk_num} ({used}/{req} block)"
        else:
            summary["description"] = f"Failed to block {enemy_label} ({used}/{req} block)"
    elif etype == "attackResolved":
        enemy_ids = best.get("enemy_ids") or []
        if enemy_ids:
            summary["target"] = enemy_ids
        atk_type = best.get("attack_type", "melee")
        atk_label = (
            "ranged attack"
            if atk_type == "ranged"
            else ("siege attack" if atk_type == "siege" else "attack")
        )
        eff_atk = best.get("effective_attack")
        armor = best.get("total_armor")
        defeated = best.get("defeated")
        fame = best.get("fame_gained")
        targets = ", ".join(_format_id(e) for e in enemy_ids) if enemy_ids else "enemies"
        if defeated:
            fame_note = f" (+{fame} fame)" if fame else ""
            summary["description"] = (
                f"Attacked {targets}: {eff_atk} {atk_label} vs {armor} armor — DEFEATED{fame_note}"
            )
        else:
            summary["description"] = (
                f"Attacked {targets}: {eff_atk} {atk_label} vs {armor} armor — insufficient"
            )
    elif etype == "damageAssigned":
        enemy_id = best.get("enemy_id")
        unit_id = best.get("target_unit_id")
        summary["target"] = unit_id or enemy_id
        enemy_label = _format_id(enemy_id) if enemy_id else "enemy"
        dmg = best.get("damage")
        wounds = best.get("wounds") or 0
        destroyed = bool(best.get("unit_destroyed"))
        poison = bool(best.get("poison"))
        paralyze = bool(best.get("paralyze"))
        if unit_id:
            if destroyed:
                outcome = "destroyed"
            elif wounds > 0:
                outcome = "poisoned" if poison else "wounded"
            else:
                outcome = "resisted"
            traits = [
                t
                for t in (
                    "Poison" if (poison and outcome != "poisoned") else None,
                    "Paralyze" if paralyze else None,
                )
                if t
            ]
            trait_note = f", {', '.join(traits)}" if traits else ""
            summary["description"] = (
                f"Assigned {dmg} damage from {enemy_label} to {_format_id(unit_id)} "
                f"({outcome}{trait_note})"
            )
        else:
            traits = [
                t
                for t in (
                    "Poison" if poison else None,
                    "Paralyze" if paralyze else None,
                )
                if t
            ]
            trait_note = f", {', '.join(traits)}" if traits else ""
            wound_word = "wound" if wounds == 1 else "wounds"
            summary["description"] = (
                f"Took {dmg} damage from {enemy_label} ({wounds} {wound_word}{trait_note})"
            )
    elif etype == "combatPhaseEnded":
        phase = best.get("phase") or ""
        phase_summary = best.get("summary")
        summary["description"] = phase_summary or f"Ended {_format_combat_phase(phase)} phase"
    elif etype == "combatPhaseChanged":
        phase = best.get("phase")
        phase_summary = best.get("summary")
        phase_label = _format_combat_phase(phase) if phase else "Next"
        summary["description"] = (
            f"— {phase_label} Phase — {phase_summary}"
            if phase_summary
            else f"— {phase_label} Phase —"
        )
    elif etype == "combatStarted":
        enemy_ids = best.get("enemy_ids") or []
        if enemy_ids:
            summary["target"] = enemy_ids
            summary["description"] = "Combat started vs " + ", ".join(
                _format_id(e) for e in enemy_ids
            )
        else:
            summary["description"] = "Combat started"
    elif etype == "combatEnded":
        parts = ["Combat ended"]
        fame = best.get("total_fame_gained")
        defeated = best.get("enemies_defeated")
        if fame:
            parts.append(f"+{fame} fame")
        if defeated is not None:
            parts.append(f"{defeated} defeated")
        summary["description"] = " — ".join(parts)
    elif etype == "unitActivated":
        uid = best.get("unit_id")
        eff = best.get("effect_description")
        if uid:
            summary["target"] = uid
        unit_label = _format_id(uid) if uid else "Unit"
        summary["description"] = f"Activated {unit_label}" + (f" — {eff}" if eff else "")
    elif etype == "skillUsed":
        sid = best.get("skill_id")
        eff = best.get("effect_description")
        if sid:
            summary["target"] = sid
        skill_label = _format_id(sid) if sid else "Skill"
        summary["description"] = f"Used {skill_label}" + (f" — {eff}" if eff else "")
    elif etype == "siteInteractionCompleted":
        inter = best.get("interaction", "interact")
        cid = best.get("card_id")
        summary["description"] = f"{inter}: {_format_id(cid)}" if cid else str(inter)
    elif etype == "rewardSelected":
        cid = best.get("card_id")
        if cid:
            summary["target"] = cid
        summary["description"] = f"Selected reward: {_format_id(cid)}" if cid else "Selected reward"
    elif etype == "actionTaken":
        atype = best.get("action_type", "action")
        detail = best.get("detail")
        if detail:
            summary["detail"] = detail
        summary["description"] = f"{atype} — {detail}" if detail else str(atype)

    return summary


def count_entries(index_path: Path) -> int | None:
    """Return total entry count from index file if available; else None (need to build)."""
    if not index_path.is_file():
        return None
    try:
        with open(index_path, encoding="utf-8") as f:
            for line in reversed(list(f)):
                line = line.strip()
                if line.startswith("total\t"):
                    total = int(line.split("\t", 1)[1])
                    return total if total >= 0 else None
    except (OSError, UnicodeDecodeError, ValueError):
        return None
    return None

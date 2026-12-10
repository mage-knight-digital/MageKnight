"""Build NDJSON + line index from a large actionTrace JSON for fast slice access."""

from __future__ import annotations

import json
import re
from pathlib import Path

from .replay_converter import ACTION_FORMAT_LEGAL_ACTION, read_artifact_action_format

INDEX_STEP = 10_000  # record byte offset every N lines


def build_ndjson_and_index(json_path: Path, ndjson_path: Path, index_path: Path) -> int:
    """Stream-parse json_path's actionTrace, write NDJSON and index. Returns total count."""
    import ijson

    count = 0
    index_entries: list[tuple[int, int]] = []

    with open(json_path, "rb") as f_in, open(ndjson_path, "w", encoding="utf-8") as f_out:
        for item in ijson.items(f_in, "actionTrace.item"):
            if count % INDEX_STEP == 0:
                index_entries.append((count, f_out.tell()))
            f_out.write(json.dumps(item, sort_keys=True) + "\n")
            count += 1

    with open(index_path, "w", encoding="utf-8") as f:
        for line_no, offset in index_entries:
            f.write(f"{line_no}\t{offset}\n")
        f.write(f"total\t{count}\n")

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
    summarises each subsequent message's events into one NDJSON line per step.
    Returns total step count.
    """
    import ijson

    action_format = read_artifact_action_format(json_path)
    count = 0
    index_entries: list[tuple[int, int]] = []
    first_skipped = False

    with open(json_path, "rb") as f_in, open(ndjson_path, "w", encoding="utf-8") as f_out:
        for msg in ijson.items(f_in, "messageLog.item", use_float=True):
            if msg.get("message_type") != "state_update":
                continue
            # Skip the initial frame (first state_update is the starting state)
            if not first_skipped:
                first_skipped = True
                continue

            payload = msg.get("payload") or {}
            events = payload.get("events") or []
            summary = _summarize_events(events)
            if summary.get("type") == "unknown" and payload.get("chosen_action") is not None:
                summary = _summarize_chosen_action(payload["chosen_action"], action_format)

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

    with open(index_path, "w", encoding="utf-8") as f:
        for line_no, offset in index_entries:
            f.write(f"{line_no}\t{offset}\n")
        f.write(f"total\t{count}\n")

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


def _humanize_pascal_case(name: str) -> str:
    """Insert spaces before capitals in PascalCase: 'EndTurn' -> 'End Turn'."""
    return re.sub(r"([a-z0-9])([A-Z])", r"\1 \2", name)


def _summarize_chosen_action(chosen_action: object, action_format: str | None) -> dict:
    """Summarize payload.chosen_action for step rows when events are empty.

    Only parses structured LegalAction dicts/unit variants when the artifact
    explicitly identifies ``action_format == "legal_action"``. Legacy debug
    strings are retained verbatim as display-only descriptions.
    """
    if action_format == ACTION_FORMAT_LEGAL_ACTION:
        if isinstance(chosen_action, str):
            return {
                "type": chosen_action,
                "description": _humanize_pascal_case(chosen_action),
            }
        if isinstance(chosen_action, dict) and len(chosen_action) == 1:
            variant, data = next(iter(chosen_action.items()))
            summary: dict = {"type": variant}
            detail_label: str | None = None
            if isinstance(data, dict):
                card_id = data.get("card_id")
                tactic_id = data.get("tactic_id")
                unit_id = data.get("unit_id")
                mana_color = data.get("mana_color")
                sideways_as = data.get("sideways_as")
                if isinstance(card_id, str):
                    summary["cardId"] = card_id
                    detail_label = _format_id(card_id)
                if isinstance(tactic_id, str):
                    summary["tacticId"] = tactic_id
                    detail_label = _format_id(tactic_id)
                if isinstance(unit_id, str):
                    summary["target"] = unit_id
                    if detail_label is None:
                        detail_label = _format_id(unit_id)
                if isinstance(mana_color, str):
                    summary["manaColor"] = mana_color
                if isinstance(sideways_as, str):
                    summary["as"] = {"sideways": sideways_as}
            variant_label = _humanize_pascal_case(variant)
            summary["description"] = (
                f"{variant_label}: {detail_label}" if detail_label else variant_label
            )
            return summary

    raw_text = (
        chosen_action
        if isinstance(chosen_action, str)
        else json.dumps(chosen_action, sort_keys=True)
    )
    return {"type": "display_only", "description": raw_text}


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
    if not index_path.exists():
        return None
    with open(index_path, encoding="utf-8") as f:
        for line in reversed(list(f)):
            line = line.strip()
            if line.startswith("total\t"):
                return int(line.split("\t", 1)[1])
    return None

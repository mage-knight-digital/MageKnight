"""Offline checkpoint leaderboard and locked-suite regression detection."""

from __future__ import annotations

import json
from pathlib import Path
from typing import Any

from .metrics import compare_case_sets
from .runner import load_cases


def _load_result(path: Path) -> dict[str, Any]:
    summary = json.loads((path / "summary.json").read_text(encoding="utf-8"))
    manifest = summary["manifest"]
    return {
        "path": path,
        "summary": summary,
        "manifest": manifest,
        "cases": load_cases(path),
        "policy_id": str(manifest["policy"]["policy_id"]),
    }


def _core_metrics(metrics: dict[str, Any]) -> dict[str, Any]:
    by_category = metrics.get("by_category", {})
    if "full_game_core" in by_category:
        return by_category["full_game_core"]
    return metrics.get("by_bucket", {}).get("full_arythea_core", metrics)


def _uses_oracle(result: dict[str, Any]) -> bool:
    manifest = result["manifest"]
    oracles = manifest.get("oracles") or {}
    policy_type = str(manifest["policy"].get("policy_type", ""))
    return (
        bool(oracles.get("combat"))
        or bool(oracles.get("commerce"))
        or policy_type.endswith("_oracle")
    )


def _is_champion_eligible(result: dict[str, Any]) -> bool:
    policy_type = str(result["manifest"]["policy"].get("policy_type", ""))
    return policy_type == "checkpoint_greedy" and not _uses_oracle(result)


def _skill_key(result: dict[str, Any]) -> tuple[float, float, float, float]:
    metrics = result["summary"]["metrics"]
    core = _core_metrics(metrics)
    mechanics_cases = [
        case for case in result["cases"]
        if case["category"] in {"combat_mechanics", "exploration_mechanics"}
    ]
    mechanics_success = (
        sum(case["success"] for case in mechanics_cases) / len(mechanics_cases)
        if mechanics_cases else 0.0
    )
    return (
        float(core["success_rate"]),
        float(core["game_score"]["mean"]),
        mechanics_success,
        -float(core["wound_efficiency"]["wounds_per_fame"]),
    )


def build_leaderboard(
    result_dirs: list[str | Path],
    *,
    baseline_policy_id: str = "random",
) -> dict[str, Any]:
    """Rank complete results and compute paired comparisons/regressions."""
    results = [_load_result(Path(path)) for path in result_dirs]
    if not results:
        raise ValueError("At least one evaluation result is required")
    hashes = {result["manifest"]["suite_hash"] for result in results}
    if len(hashes) != 1:
        raise ValueError("Leaderboard results must use exactly the same suite hash")
    if any(not result["manifest"].get("complete_suite") for result in results):
        raise ValueError("Locked leaderboard requires complete-suite results")
    expected_cases = {case["case_id"] for case in results[0]["cases"]}
    if any(
        {case["case_id"] for case in result["cases"]} != expected_cases
        for result in results[1:]
    ):
        raise ValueError("Leaderboard results must contain identical frozen case IDs")

    ranked = sorted(results, key=_skill_key, reverse=True)
    eligible = [result for result in ranked if _is_champion_eligible(result)]
    champion = eligible[0] if eligible else ranked[0]
    thresholds = results[0]["manifest"].get("regression_thresholds", {})
    baseline = next(
        (result for result in results if result["policy_id"] == baseline_policy_id),
        None,
    )
    show_city_conquest = any(
        case.get("success_metric") == "all_cities_conquered"
        or case.get("scenario_id") == "solo_conquest"
        for case in results[0]["cases"]
    )

    rows: list[dict[str, Any]] = []
    for rank, result in enumerate(ranked, start=1):
        metrics = result["summary"]["metrics"]
        core = _core_metrics(metrics)
        is_oracle = _uses_oracle(result)
        row: dict[str, Any] = {
            "rank": rank,
            "policy_id": result["policy_id"],
            "policy_type": result["manifest"]["policy"]["policy_type"],
            "is_oracle_anchor": is_oracle,
            "core_success_rate": core["success_rate"],
            "core_mean_score": core["game_score"]["mean"],
            "core_mean_fame": core["fame"]["mean"],
            "core_mean_wounds": core["final_wounds"]["mean"],
            "overall_success_rate": metrics["success_rate"],
            "is_champion": result is champion,
            "result_dir": str(result["path"]),
        }
        if show_city_conquest:
            row["core_city_1_conquest_rate"] = float(core.get("city_1_conquest_rate", 0.0))
            row["core_city_2_conquest_rate"] = float(core.get("city_2_conquest_rate", 0.0))
        if baseline is not None and result is not baseline:
            row["vs_baseline"] = compare_case_sets(result["cases"], baseline["cases"])
        if result is not champion:
            comparison = compare_case_sets(result["cases"], champion["cases"])
            champion_core = _core_metrics(champion["summary"]["metrics"])
            core_completion_drop = max(
                0.0,
                float(champion_core["success_rate"]) - float(core["success_rate"]),
            )
            core_score_drop = max(
                0.0,
                float(champion_core["game_score"]["mean"])
                - float(core["game_score"]["mean"]),
            )
            paired_loss_rate = (
                comparison["losses"] / comparison["paired_cases"]
                if comparison["paired_cases"] else 0.0
            )
            failures: list[str] = []
            if core_completion_drop > thresholds.get("max_core_completion_drop", 0.05):
                failures.append("core_completion")
            if core_score_drop > thresholds.get("max_core_mean_score_drop", 2.0):
                failures.append("core_score")
            if paired_loss_rate > thresholds.get("max_overall_paired_loss_rate", 0.55):
                failures.append("paired_losses")
            row["vs_champion"] = comparison
            row["regression_gate"] = {
                "passed": not failures,
                "failed_checks": failures,
                "core_completion_drop": core_completion_drop,
                "core_mean_score_drop": core_score_drop,
                "mean_wound_increase": max(0.0, comparison["mean_wound_delta"]),
                "paired_loss_rate": paired_loss_rate,
            }
        else:
            row["regression_gate"] = {
                "passed": True,
                "failed_checks": [],
                "reference": "champion",
            }
        rows.append(row)
    return {
        "schema_version": 1,
        "suite_id": results[0]["manifest"]["suite_id"],
        "suite_hash": results[0]["manifest"]["suite_hash"],
        "baseline_policy_id": baseline["policy_id"] if baseline else None,
        "champion_policy_id": champion["policy_id"],
        "champion_is_pure_neural": _is_champion_eligible(champion),
        "regression_thresholds": thresholds,
        "rows": rows,
    }


def leaderboard_markdown(leaderboard: dict[str, Any]) -> str:
    rows = leaderboard["rows"]
    show_city_conquest = any(
        "core_city_1_conquest_rate" in row or "core_city_2_conquest_rate" in row
        for row in rows
    )
    if show_city_conquest:
        header = "| Rank | Policy | Core completion | City 1 | City 2 | Core score | Core fame | Wounds | Overall success | Gate |"
        sep = "|---:|---|---:|---:|---:|---:|---:|---:|---:|:---:|"
    else:
        header = "| Rank | Policy | Core completion | Core score | Core fame | Wounds | Overall success | Gate |"
        sep = "|---:|---|---:|---:|---:|---:|---:|:---:|"
    lines = [
        f"# {leaderboard['suite_id']} leaderboard",
        "",
        header,
        sep,
    ]
    for row in rows:
        marker = " ★" if row["is_champion"] else ""
        anchor = " (oracle anchor)" if row.get("is_oracle_anchor") else ""
        if show_city_conquest:
            lines.append(
                f"| {row['rank']} | {row['policy_id']}{marker}{anchor} | "
                f"{row['core_success_rate']:.1%} | "
                f"{row.get('core_city_1_conquest_rate', 0.0):.1%} | "
                f"{row.get('core_city_2_conquest_rate', 0.0):.1%} | "
                f"{row['core_mean_score']:.2f} | "
                f"{row['core_mean_fame']:.2f} | {row['core_mean_wounds']:.2f} | "
                f"{row['overall_success_rate']:.1%} | "
                f"{'PASS' if row['regression_gate']['passed'] else 'FAIL'} |"
            )
        else:
            lines.append(
                f"| {row['rank']} | {row['policy_id']}{marker}{anchor} | "
                f"{row['core_success_rate']:.1%} | {row['core_mean_score']:.2f} | "
                f"{row['core_mean_fame']:.2f} | {row['core_mean_wounds']:.2f} | "
                f"{row['overall_success_rate']:.1%} | "
                f"{'PASS' if row['regression_gate']['passed'] else 'FAIL'} |"
            )
    lines.extend([
        "",
        f"Champion: **{leaderboard['champion_policy_id']}**",
        f"Fixed baseline: **{leaderboard['baseline_policy_id']}**",
        "",
    ])
    return "\n".join(lines)


def write_leaderboard(leaderboard: dict[str, Any], output: str | Path) -> None:
    target = Path(output)
    target.mkdir(parents=True, exist_ok=True)
    (target / "leaderboard.json").write_text(
        json.dumps(leaderboard, indent=2, sort_keys=True), encoding="utf-8",
    )
    (target / "leaderboard.md").write_text(
        leaderboard_markdown(leaderboard), encoding="utf-8",
    )

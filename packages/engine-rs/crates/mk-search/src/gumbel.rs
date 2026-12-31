//! Gumbel AlphaZero / MCTX math: deterministic seeding, Gumbel sampling,
//! Sequential Halving visit schedules, completed-Q mixing & normalization,
//! and Danihelka et al. Eq. 11 interior selection.

use std::cmp::Ordering;

use mk_types::rng::RngState;

/// Domain tag separating root determinization seeds from root Gumbel noise seeds.
const DOMAIN_DETERMINIZE: u64 = 0xD1B5_4A32_D192_ED03;
const DOMAIN_GUMBEL: u64 = 0x94D0_49BB_1331_11EB;

/// Clamp bounds for uniform `u` in `Gumbel = -ln(-ln(u))` (computed in `f64`
/// because `1.0_f32 - 1e-7_f32 == 1.0_f32` would yield `+inf`).
const GUMBEL_U_MIN: f64 = 1e-7;
const GUMBEL_U_MAX: f64 = 1.0 - 1e-7;

/// Zero-span guard matching MCTX Q-normalization.
const Q_SPAN_EPS: f64 = 1e-8;

/// SplitMix64 mixing function for Rayon-thread-independent seed derivation.
fn splitmix64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

/// Derive a deterministic `u32` seed for determinizing `(search_seed, root_idx, world_idx)`.
pub fn derive_world_seed(search_seed: u64, root_idx: usize, world_idx: usize) -> u32 {
    let h0 = splitmix64(search_seed ^ DOMAIN_DETERMINIZE);
    let h1 = splitmix64(h0 ^ (root_idx as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15));
    let h2 = splitmix64(h1 ^ (world_idx as u64).wrapping_mul(0xBF58_476D_1CE4_E5B9));
    (h2 ^ (h2 >> 32)) as u32
}

/// Derive a deterministic `u32` seed for root Gumbel noise `(search_seed, root_idx)`.
pub fn derive_gumbel_seed(search_seed: u64, root_idx: usize) -> u32 {
    let h0 = splitmix64(search_seed ^ DOMAIN_GUMBEL);
    let h1 = splitmix64(h0 ^ (root_idx as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15));
    (h1 ^ (h1 >> 32)) as u32
}

/// Sample `num_actions` i.i.d. Gumbel(0, 1) draws scaled by `gumbel_scale`.
///
/// Uses `f64` internally so `u.clamp(1e-7, 1.0 - 1e-7)` never rounds to `1.0`.
pub fn sample_gumbel_noise(num_actions: usize, gumbel_scale: f32, seed: u32) -> Vec<f32> {
    if gumbel_scale == 0.0 {
        return vec![0.0; num_actions];
    }
    let scale = f64::from(gumbel_scale);
    let mut rng = RngState::new(seed);
    (0..num_actions)
        .map(|_| {
            let u = rng.next_f64().clamp(GUMBEL_U_MIN, GUMBEL_U_MAX);
            (scale * (-(-u.ln()).ln())) as f32
        })
        .collect()
}

/// One phase of MCTX Sequential Halving.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HalvingPhase {
    /// Number of top surviving actions visited during this phase.
    pub num_considered: usize,
    /// Base extra visits allocated to each of the `num_considered` candidates.
    pub extra_visits_per_action: usize,
    /// Extra 1-visit top-up for the top `remainder_visits` candidates when `B` is
    /// not evenly divisible in the final phase (`0 <= remainder_visits < num_considered`).
    pub remainder_visits: usize,
}

impl HalvingPhase {
    /// Total simulations executed during this phase.
    pub fn total_visits(&self) -> usize {
        self.num_considered * self.extra_visits_per_action + self.remainder_visits
    }

    /// Visits allocated to candidate position `rank` (`0..self.num_considered`).
    pub fn visits_for_rank(&self, rank: usize) -> usize {
        self.extra_visits_per_action + usize::from(rank < self.remainder_visits)
    }
}

/// Compute the MCTX Sequential Halving visit schedule summing to exact budget `num_simulations`.
///
/// Mirrors Danihelka et al. Algorithm 2 / MCTX `get_sequence_of_considered_visits`:
/// - `k = min(max_considered_actions, num_actions, num_simulations)`
/// - `P = ceil(log2(k))` phases (1 phase when `k == 1`)
/// - Candidate counts halve via `m_{p+1} = ceil(m_p / 2)` so non-powers-of-2 end at 2 finalists
/// - Leftover remainder visits go to the final phase so total visits always equal `num_simulations`
pub fn sequential_halving_schedule(
    num_simulations: usize,
    max_considered_actions: usize,
    num_actions: usize,
) -> Vec<HalvingPhase> {
    if num_simulations == 0 || num_actions <= 1 || max_considered_actions == 0 {
        return Vec::new();
    }

    let k = max_considered_actions
        .min(num_actions)
        .min(num_simulations);

    if k == 1 {
        return vec![HalvingPhase {
            num_considered: 1,
            extra_visits_per_action: num_simulations,
            remainder_visits: 0,
        }];
    }

    let num_phases = (usize::BITS - (k - 1).leading_zeros()) as usize;
    let mut schedule = Vec::with_capacity(num_phases);
    let mut remaining = num_simulations;
    let mut m = k;

    for p in 0..num_phases {
        if remaining == 0 {
            break;
        }
        let is_last = p + 1 == num_phases;
        if is_last || remaining < m {
            let eff_m = m.min(remaining);
            let extra = remaining / eff_m;
            let rem = remaining % eff_m;
            schedule.push(HalvingPhase {
                num_considered: eff_m,
                extra_visits_per_action: extra,
                remainder_visits: rem,
            });
            break;
        }

        let base = (num_simulations / (num_phases * m)).max(1);
        let extra = base.min(remaining / m);
        schedule.push(HalvingPhase {
            num_considered: m,
            extra_visits_per_action: extra,
            remainder_visits: 0,
        });
        remaining -= m * extra;
        m = m.div_ceil(2);
    }

    schedule
}

/// Output of MCTX `qtransform_completed_by_mix_value`.
#[derive(Debug, Clone, PartialEq)]
pub struct QTransformOutput {
    pub v_mix: f32,
    pub sigma: Vec<f32>,
    pub pi_improved: Vec<f32>,
}

/// Numerically stable softmax computed in `f64` and returned in `f64`.
fn softmax_f64(logits: &[f64]) -> Vec<f64> {
    if logits.is_empty() {
        return Vec::new();
    }
    let max_val = logits
        .iter()
        .copied()
        .fold(f64::NEG_INFINITY, f64::max);
    let mut exps: Vec<f64> = logits.iter().map(|&x| (x - max_val).exp()).collect();
    let sum: f64 = exps.iter().sum();
    if sum > 0.0 && sum.is_finite() {
        for p in &mut exps {
            *p /= sum;
        }
        exps
    } else {
        vec![1.0 / logits.len() as f64; logits.len()]
    }
}

/// Exact MCTX `qtransform_completed_by_mix_value`:
///
/// - `v_mix = (v_pi + (sum_N / sum_{N>0} pi(b)) * sum_{N>0} pi(b) Q(b)) / (1 + sum_N)`
///   (falls back to `v_pi` when `sum_N == 0` or `sum_{N>0} pi(b) == 0`).
/// - `completedQ(a) = Q(a)` if `N(a) > 0` else `v_mix`.
/// - `min_q = min(v_mix, min_{N>0} Q)`, `max_q = max(v_mix, max_{N>0} Q)`.
/// - `q_norm(a) = 0.0` if `max_q - min_q < 1e-8`, else `(completedQ(a) - min_q) / max(max_q - min_q, q_min_span)`.
/// - `sigma(a) = (c_visit + max_b N(b)) * c_scale * q_norm(a)`.
/// - `pi_improved = softmax(l + sigma)`.
pub fn qtransform_completed_by_mix_value(
    logits: &[f32],
    visit_counts: &[u32],
    value_sums: &[f64],
    v_pi: f32,
    c_visit: f32,
    c_scale: f32,
    q_min_span: f32,
) -> QTransformOutput {
    let n = logits.len();
    assert_eq!(visit_counts.len(), n, "visit_counts length mismatch");
    assert_eq!(value_sums.len(), n, "value_sums length mismatch");

    if n == 0 {
        return QTransformOutput {
            v_mix: v_pi,
            sigma: Vec::new(),
            pi_improved: Vec::new(),
        };
    }

    let logits_f64: Vec<f64> = logits.iter().map(|&x| f64::from(x)).collect();
    let pi = softmax_f64(&logits_f64);

    let sum_n: u64 = visit_counts.iter().map(|&c| u64::from(c)).sum();
    let v_pi_f64 = f64::from(v_pi);

    let v_mix_f64 = if sum_n == 0 {
        v_pi_f64
    } else {
        let sum_visited_pi: f64 = (0..n)
            .filter(|&a| visit_counts[a] > 0)
            .map(|a| pi[a])
            .sum();
        if sum_visited_pi == 0.0 {
            v_pi_f64
        } else {
            // WHY: Compute the prior-weighted mean over visited actions via a visited-subset
            // softmax rather than `(sum_n / sum_visited_pi) * sum(pi * Q)`. Algebraically
            // identical when `sum_visited_pi > 0`, while avoiding `f64` overflow/underflow
            // when visited actions have subnormal priors (e.g. `logits = [0, -710]`).
            let max_visited_logit = (0..n)
                .filter(|&a| visit_counts[a] > 0)
                .map(|a| logits_f64[a])
                .fold(f64::NEG_INFINITY, f64::max);
            let mut visited_exp_sum = 0.0_f64;
            let mut visited_weighted_q = 0.0_f64;
            for a in 0..n {
                if visit_counts[a] > 0 {
                    let w = (logits_f64[a] - max_visited_logit).exp();
                    let q_a = value_sums[a] / f64::from(visit_counts[a]);
                    visited_exp_sum += w;
                    visited_weighted_q += w * q_a;
                }
            }
            let mean_visited_q = visited_weighted_q / visited_exp_sum;
            (v_pi_f64 + (sum_n as f64) * mean_visited_q) / (1.0 + sum_n as f64)
        }
    };

    let completed_q: Vec<f64> = (0..n)
        .map(|a| {
            if visit_counts[a] > 0 {
                value_sums[a] / f64::from(visit_counts[a])
            } else {
                v_mix_f64
            }
        })
        .collect();
    // WHY: Take extrema over `completed_q` (exact MCTX `qtransform_completed_by_mix_value`)
    // so `v_mix` enters the normalization span only when at least one action is unvisited.
    let min_q = completed_q.iter().copied().fold(f64::INFINITY, f64::min);
    let max_q = completed_q
        .iter()
        .copied()
        .fold(f64::NEG_INFINITY, f64::max);

    let span = max_q - min_q;
    let max_n = visit_counts.iter().copied().max().unwrap_or(0) as f64;
    let scale = (f64::from(c_visit) + max_n) * f64::from(c_scale);
    let min_span = f64::from(q_min_span);

    let mut sigma_f64 = Vec::with_capacity(n);
    let mut improved_logits = Vec::with_capacity(n);
    for a in 0..n {
        let q_norm = if span < Q_SPAN_EPS {
            0.0
        } else {
            (completed_q[a] - min_q) / span.max(min_span)
        };
        let s = scale * q_norm;
        sigma_f64.push(s);
        improved_logits.push(logits_f64[a] + s);
    }

    let pi_improved_f64 = softmax_f64(&improved_logits);

    QTransformOutput {
        v_mix: v_mix_f64 as f32,
        sigma: sigma_f64.into_iter().map(|s| s as f32).collect(),
        pi_improved: pi_improved_f64.into_iter().map(|p| p as f32).collect(),
    }
}

/// Rank candidate indices descending by `score(a)` with deterministic tie-breaking
/// (higher score first, then smaller action index).
pub fn rank_candidates_descending(candidates: &mut [usize], score_fn: impl Fn(usize) -> f64) {
    candidates.sort_by(|&a, &b| {
        let sa = score_fn(a);
        let sb = score_fn(b);
        sb.total_cmp(&sa).then_with(|| a.cmp(&b))
    });
}

/// Interior deterministic selection (Danihelka et al. Eq. 11):
/// `argmax_a (pi_improved(a) - (N(a) + virtual_N(a)) / (1 + sum_b (N(b) + virtual_N(b))))`
///
/// Skips actions where `is_blocked(a)` returns `true` (e.g. path-ancestor cycle guard).
/// Returns `None` only when all actions are blocked or `pi_improved` is empty.
pub fn select_interior_action(
    pi_improved: &[f32],
    visit_counts: &[u32],
    virtual_visits: &[u32],
    is_blocked: impl Fn(usize) -> bool,
) -> Option<usize> {
    let n = pi_improved.len();
    assert_eq!(visit_counts.len(), n, "visit_counts length mismatch");
    assert_eq!(virtual_visits.len(), n, "virtual_visits length mismatch");

    let total_effective: u64 = (0..n)
        .map(|a| u64::from(visit_counts[a]) + u64::from(virtual_visits[a]))
        .sum();
    let denom = 1.0 + total_effective as f64;

    let mut best: Option<(usize, f64)> = None;
    for a in 0..n {
        if is_blocked(a) {
            continue;
        }
        let eff_n = (u64::from(visit_counts[a]) + u64::from(virtual_visits[a])) as f64;
        let score = f64::from(pi_improved[a]) - eff_n / denom;
        match best {
            None => best = Some((a, score)),
            Some((best_a, best_score)) => {
                if score.total_cmp(&best_score) == Ordering::Greater
                    || (score.total_cmp(&best_score) == Ordering::Equal && a < best_a)
                {
                    best = Some((a, score));
                }
            }
        }
    }

    best.map(|(a, _)| a)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sequential_halving_sums_to_exact_budget_across_grid() {
        for b in 1..=128 {
            for m in 1..=24 {
                for a in 2..=32 {
                    let sched = sequential_halving_schedule(b, m, a);
                    let total: usize = sched.iter().map(HalvingPhase::total_visits).sum();
                    assert_eq!(
                        total, b,
                        "schedule sum mismatch for B={b}, m={m}, A={a}: {sched:?}"
                    );
                    for w in sched.windows(2) {
                        assert!(
                            w[0].num_considered >= w[1].num_considered,
                            "candidate counts must be non-increasing: {sched:?}"
                        );
                    }
                    for phase in &sched {
                        assert!(phase.num_considered <= a.min(m).min(b));
                        assert!(phase.remainder_visits < phase.num_considered);
                    }
                }
            }
        }
    }

    #[test]
    fn sequential_halving_matches_canonical_mctx_schedules() {
        // B=16, m=4, A=10 => Phase 0: 4 actions x 2 visits (8), Phase 1: 2 actions x 4 visits (8)
        let s16_4 = sequential_halving_schedule(16, 4, 10);
        assert_eq!(
            s16_4,
            vec![
                HalvingPhase {
                    num_considered: 4,
                    extra_visits_per_action: 2,
                    remainder_visits: 0,
                },
                HalvingPhase {
                    num_considered: 2,
                    extra_visits_per_action: 4,
                    remainder_visits: 0,
                },
            ]
        );

        // B=64, m=16, A=30 => 4 phases of 16 visits each: 16x1, 8x2, 4x4, 2x8
        let s64_16 = sequential_halving_schedule(64, 16, 30);
        assert_eq!(
            s64_16,
            vec![
                HalvingPhase {
                    num_considered: 16,
                    extra_visits_per_action: 1,
                    remainder_visits: 0,
                },
                HalvingPhase {
                    num_considered: 8,
                    extra_visits_per_action: 2,
                    remainder_visits: 0,
                },
                HalvingPhase {
                    num_considered: 4,
                    extra_visits_per_action: 4,
                    remainder_visits: 0,
                },
                HalvingPhase {
                    num_considered: 2,
                    extra_visits_per_action: 8,
                    remainder_visits: 0,
                },
            ]
        );

        // Forced-action / zero-budget returns empty schedule
        assert!(sequential_halving_schedule(0, 16, 10).is_empty());
        assert!(sequential_halving_schedule(16, 16, 1).is_empty());
    }

    #[test]
    fn qtransform_numerical_soundness_across_regimes() {
        struct Case<'a> {
            name: &'a str,
            logits: &'a [f32],
            visits: &'a [u32],
            sums: &'a [f64],
            v_pi: f32,
            q_min_span: f32,
        }
        let cases = [
            Case {
                name: "negative_scores",
                logits: &[0.1, -0.2, 0.3],
                visits: &[2, 1, 0],
                sums: &[-60.0, -10.0, 0.0],
                v_pi: -20.0,
                q_min_span: 0.0,
            },
            Case {
                name: "large_scores",
                logits: &[1.0, 0.5, -1.0],
                visits: &[3, 2, 0],
                sums: &[450.0, 640.0, 0.0],
                v_pi: 200.0,
                q_min_span: 0.0,
            },
            Case {
                name: "zero_span_identical",
                logits: &[0.2, -0.4],
                visits: &[4, 4],
                sums: &[168.0, 168.0],
                v_pi: 42.0,
                q_min_span: 0.0,
            },
            Case {
                name: "single_action",
                logits: &[0.5],
                visits: &[3],
                sums: &[15.0],
                v_pi: 4.0,
                q_min_span: 0.0,
            },
            Case {
                name: "unvisited_root",
                logits: &[1.5, -0.5, 0.0],
                visits: &[0, 0, 0],
                sums: &[0.0, 0.0, 0.0],
                v_pi: 12.5,
                q_min_span: 0.0,
            },
            Case {
                name: "with_q_min_span",
                logits: &[0.0, 0.0],
                visits: &[2, 2],
                sums: &[2.0, 2.2],
                v_pi: 1.0,
                q_min_span: 10.0,
            },
            Case {
                name: "extreme_clamped_logits",
                logits: &[50.0, -50.0, 0.0],
                visits: &[0, 2, 1],
                sums: &[0.0, 20.0, 15.0],
                v_pi: 5.0,
                q_min_span: 0.0,
            },
        ];

        for c in &cases {
            let out = qtransform_completed_by_mix_value(
                c.logits,
                c.visits,
                c.sums,
                c.v_pi,
                50.0,
                1.0,
                c.q_min_span,
            );
            assert!(out.v_mix.is_finite(), "{}: v_mix not finite", c.name);
            assert_eq!(out.sigma.len(), c.logits.len());
            assert_eq!(out.pi_improved.len(), c.logits.len());
            let sum_pi: f32 = out.pi_improved.iter().sum();
            assert!(
                (sum_pi - 1.0).abs() < 1e-5,
                "{}: pi_improved sum {sum_pi} != 1.0",
                c.name
            );
            for (i, (&s, &p)) in out.sigma.iter().zip(&out.pi_improved).enumerate() {
                assert!(s.is_finite(), "{}[{i}]: sigma not finite", c.name);
                assert!(
                    p.is_finite() && (0.0..=1.0).contains(&p),
                    "{}[{i}]: invalid prob {p}",
                    c.name
                );
            }
        }

        // Zero-span identical Q values produce sigma == 0.0 identically
        let out_zero = qtransform_completed_by_mix_value(
            &[0.2, -0.4],
            &[4, 4],
            &[168.0, 168.0],
            42.0,
            50.0,
            1.0,
            0.0,
        );
        assert_eq!(out_zero.sigma, vec![0.0, 0.0]);
        assert!((out_zero.v_mix - 42.0).abs() < 1e-5);

        // Subnormal visited prior (`logits = [0, -710]`) must yield exact v_mix = 0.5 without overflow
        let out_subnormal = qtransform_completed_by_mix_value(
            &[0.0, -710.0],
            &[0, 1],
            &[0.0, 1.0],
            0.0,
            50.0,
            1.0,
            0.0,
        );
        assert!(
            (out_subnormal.v_mix - 0.5).abs() < 1e-6,
            "subnormal visited prior overflowed v_mix: got {}",
            out_subnormal.v_mix
        );
        assert!(out_subnormal.sigma.iter().all(|s| s.is_finite()));
        assert!((out_subnormal.pi_improved.iter().sum::<f32>() - 1.0).abs() < 1e-5);

        // When every action is visited, `v_mix` must NOT stretch the Q-normalization span.
        let out_all_visited = qtransform_completed_by_mix_value(
            &[0.0, 0.0],
            &[1, 1],
            &[0.0, 1.0],
            100.0,
            50.0,
            1.0,
            0.0,
        );
        assert!(out_all_visited.sigma[0].abs() < 1e-6);
        assert!(
            (out_all_visited.sigma[1] - 51.0).abs() < 1e-4,
            "expected sigma[1] == 51.0, got {}",
            out_all_visited.sigma[1]
        );
        assert!(
            out_all_visited.pi_improved[1] > 0.9999,
            "expected pi_improved[1] near 1.0, got {}",
            out_all_visited.pi_improved[1]
        );

        // Independent nonuniform-prior oracle:
        // logits = [ln(3), 0, -1] => visited prior ratio 3:1 (0.75 vs 0.25)
        // visits = [2, 1, 0], sums = [20, 20, 0] => Q = [10, 20], weighted mean = 12.5
        // v_pi = 4 => v_mix = (4 + 3 * 12.5) / 4 = 10.375
        // completed_q = [10, 20, 10.375], span = 10, scale = (50 + 2) * 1 = 52
        // sigma = [0.0, 52.0, 1.95]
        let out_nonuniform = qtransform_completed_by_mix_value(
            &[3.0_f32.ln(), 0.0, -1.0],
            &[2, 1, 0],
            &[20.0, 20.0, 0.0],
            4.0,
            50.0,
            1.0,
            0.0,
        );
        assert!(
            (out_nonuniform.v_mix - 10.375).abs() < 1e-5,
            "expected v_mix == 10.375, got {}",
            out_nonuniform.v_mix
        );
        assert!(out_nonuniform.sigma[0].abs() < 1e-5);
        assert!((out_nonuniform.sigma[1] - 52.0).abs() < 1e-4);
        assert!(
            (out_nonuniform.sigma[2] - 1.95).abs() < 1e-4,
            "expected sigma[2] == 1.95, got {}",
            out_nonuniform.sigma[2]
        );
    }

    #[test]
    fn gumbel_noise_is_finite_and_zero_when_scale_zero() {
        assert_eq!(sample_gumbel_noise(5, 0.0, 42), vec![0.0; 5]);
        let draws = sample_gumbel_noise(200, 1.0, 12345);
        assert!(draws.iter().all(|g| g.is_finite()));
        assert!(draws.iter().any(|&g| g != draws[0]));
    }

    #[test]
    fn interior_selection_respects_virtual_visits_and_cycle_guard() {
        let pi = [0.5, 0.5, 0.0];
        // Tie broken to action 0 initially
        assert_eq!(select_interior_action(&pi, &[0, 0, 0], &[0, 0, 0], |_| false), Some(0));
        // Virtual visit on action 0 steers second in-flight simulation to action 1
        assert_eq!(select_interior_action(&pi, &[0, 0, 0], &[1, 0, 0], |_| false), Some(1));
        // Blocking action 0 and 1 picks action 2
        assert_eq!(
            select_interior_action(&pi, &[0, 0, 0], &[0, 0, 0], |a| a < 2),
            Some(2)
        );
        // Blocking all actions returns None cleanly
        assert_eq!(select_interior_action(&pi, &[0, 0, 0], &[0, 0, 0], |_| true), None);
    }
}

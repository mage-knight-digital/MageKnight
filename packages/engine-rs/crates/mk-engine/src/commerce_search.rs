//! Commerce interaction oracle — finds optimal influence generation and purchases.
//!
//! Given a `GameState` where the player is interacting at a site (IS_INTERACTING),
//! finds the optimal card play + purchase sequence via DFS. Much simpler and faster
//! than combat search (3-7 depth, 8-15 branching vs combat's 15-50 depth, 20-50 branching).
//!
//! Follows the same architecture as `combat_search.rs`:
//! 1. **Transposition table** — hashes interaction-relevant state to skip permutations
//! 2. **Greedy seeding** — heuristic rollouts to establish initial lower bound
//! 3. **Configurable eval weights** — tune wound/spell/AA/unit values per training run
//!
//! # Usage
//!
//! ```ignore
//! use mk_engine::commerce_search::{search_commerce, CommerceSearchConfig};
//!
//! let result = search_commerce(&state, &CommerceSearchConfig::default());
//! println!("Score: {}, actions: {}", result.score, result.actions.len());
//! ```

use std::collections::HashSet;
use std::hash::{Hash, Hasher};

use mk_data::cards::CARD_WOUND;
use mk_types::enums::DeedCardType;
use mk_types::legal_action::{LegalAction, LegalActionSet};
use mk_types::modifier::ModifierEffect;
use mk_types::state::{GameState, PlayerFlags};

use crate::action_pipeline::{apply_legal_action, ApplyResult};
use crate::legal_actions::enumerate_legal_actions;
use crate::undo::UndoStack;

// =============================================================================
// Public API
// =============================================================================

/// Configuration for the commerce search.
pub struct CommerceSearchConfig {
    /// Maximum number of nodes to visit before stopping.
    pub node_limit: u64,
    /// Number of greedy rollouts to seed the search with a lower bound.
    pub seed_rollouts: u32,
    /// Eval weights for the commerce score function.
    pub eval_weights: CommerceEvalWeights,
}

/// Tunable weights for the commerce evaluation function.
///
/// The oracle maximizes a composite score of purchases made during interaction,
/// penalized by resources consumed.
#[derive(Debug, Clone, Copy)]
pub struct CommerceEvalWeights {
    /// Value per wound healed (~2 game score points).
    pub wound_healed: f64,
    /// Value per spell gained (knowledge +2).
    pub spell_gained: f64,
    /// Value per advanced action gained (knowledge +1 + card quality).
    pub aa_gained: f64,
    /// Value per artifact gained (loot +2, artifacts are strong).
    pub artifact_gained: f64,
    /// Value per unit level recruited (leader +1/level + combat utility).
    pub unit_recruited_per_level: f64,
    /// Bonus for dismissing a wounded unit (replaced by fresh recruit).
    pub unit_dismissed_wounded: f64,
    /// Penalty per unspent influence point (encourages efficiency).
    pub influence_wasted: f64,
    /// Penalty per crystal spent during commerce.
    pub crystal_spent: f64,
    /// Penalty per card played from hand during commerce (encourages card efficiency).
    pub card_spent: f64,
}

impl Default for CommerceEvalWeights {
    fn default() -> Self {
        Self {
            wound_healed: 200.0,
            spell_gained: 200.0,
            aa_gained: 150.0,
            artifact_gained: 250.0,
            unit_recruited_per_level: 150.0,
            unit_dismissed_wounded: 50.0,
            influence_wasted: 10.0,
            crystal_spent: 50.0,
            card_spent: 20.0,
        }
    }
}

impl Default for CommerceSearchConfig {
    fn default() -> Self {
        Self {
            node_limit: 1_000_000,
            seed_rollouts: 200,
            eval_weights: CommerceEvalWeights::default(),
        }
    }
}

/// Result of the commerce search.
#[derive(Debug, Clone)]
pub struct CommerceSearchResult {
    /// Composite score (higher = better).
    pub score: f64,
    /// Number of wounds healed.
    pub wounds_healed: u32,
    /// Number of spells gained.
    pub spells_gained: u32,
    /// Number of advanced actions gained.
    pub aas_gained: u32,
    /// Number of artifacts gained.
    pub artifacts_gained: u32,
    /// Number of units recruited.
    pub units_recruited: u32,
    /// Total influence generated during interaction.
    pub influence_generated: u32,
    /// Optimal action sequence from the search.
    pub actions: Vec<LegalAction>,
    /// Number of nodes visited during the search.
    pub nodes_visited: u64,
    /// Number of transposition hits.
    pub transpositions: u64,
    /// Whether the search exhausted the full tree.
    pub complete: bool,
}

/// Search for the optimal commerce interaction from the current state.
///
/// The state must have IS_INTERACTING set on the current player.
/// Returns the best action sequence found within the node budget.
pub fn search_commerce(state: &GameState, config: &CommerceSearchConfig) -> CommerceSearchResult {
    let pre = PreCommerceSnapshot::from_state(state);
    let action_set = filter_commerce_actions(&enumerate_legal_actions(state, 0));
    let weights = &config.eval_weights;

    let mut stats = DfsStats::new();

    // Seed with greedy rollouts.
    if config.seed_rollouts > 0 {
        if let Some((seed_score, seed_path)) =
            greedy_seed(state, &action_set, &pre, config.seed_rollouts, weights)
        {
            stats.best_score = Some(seed_score);
            stats.best_path = seed_path;
        }
    }

    // Run exhaustive DFS.
    let mut path = Vec::new();
    dfs(
        state,
        &action_set,
        &mut stats,
        config.node_limit,
        &pre,
        &mut path,
        weights,
    );

    let complete = stats.nodes_visited < config.node_limit;

    match stats.best_score {
        Some(score) => CommerceSearchResult {
            score: score.total,
            wounds_healed: score.wounds_healed,
            spells_gained: score.spells_gained,
            aas_gained: score.aas_gained,
            artifacts_gained: score.artifacts_gained,
            units_recruited: score.units_recruited,
            influence_generated: score.influence_generated,
            actions: stats.best_path,
            nodes_visited: stats.nodes_visited,
            transpositions: stats.transpositions,
            complete,
        },
        None => {
            // No valid interaction found — return empty (EndTurn immediately)
            CommerceSearchResult {
                score: 0.0,
                wounds_healed: 0,
                spells_gained: 0,
                aas_gained: 0,
                artifacts_gained: 0,
                units_recruited: 0,
                influence_generated: 0,
                actions: Vec::new(),
                nodes_visited: stats.nodes_visited,
                transpositions: stats.transpositions,
                complete: true,
            }
        }
    }
}

// =============================================================================
// Evaluation
// =============================================================================

#[derive(Clone)]
struct PreCommerceSnapshot {
    wound_count: u32,
    spell_count: u32,
    aa_count: u32,
    artifact_count: u32,
    unit_count: usize,
    unit_level_sum: u32,
    wounded_unit_count: usize,
    crystals_total: u8,
    influence_points: u32,
    play_area_size: usize,
}

impl PreCommerceSnapshot {
    fn from_state(state: &GameState) -> Self {
        let player = &state.players[0];

        let mut wound_count = 0u32;
        let mut spell_count = 0u32;
        let mut aa_count = 0u32;
        let mut artifact_count = 0u32;
        for card_id in crate::scoring::owned_player_cards(player) {
            if card_id.as_str() == CARD_WOUND {
                wound_count += 1;
            }
            if let Some(card_def) = mk_data::cards::get_card(card_id.as_str()) {
                match card_def.card_type {
                    DeedCardType::Spell => spell_count += 1,
                    DeedCardType::AdvancedAction => aa_count += 1,
                    DeedCardType::Artifact => artifact_count += 1,
                    _ => {}
                }
            }
        }

        let unit_level_sum: u32 = player.units.iter().map(|u| u.level as u32).sum();
        let wounded_unit_count = player.units.iter().filter(|u| u.wounded).count();

        Self {
            wound_count,
            spell_count,
            aa_count,
            artifact_count,
            unit_count: player.units.len(),
            unit_level_sum,
            wounded_unit_count,
            crystals_total: player.crystals.red
                + player.crystals.blue
                + player.crystals.green
                + player.crystals.white,
            influence_points: player.influence_points,
            play_area_size: player.play_area.len(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct CommerceScore {
    wounds_healed: u32,
    spells_gained: u32,
    aas_gained: u32,
    artifacts_gained: u32,
    units_recruited: u32,
    influence_generated: u32,
    total: f64,
}

impl CommerceScore {
    fn evaluate(pre: &PreCommerceSnapshot, state: &GameState, w: &CommerceEvalWeights) -> Self {
        let player = &state.players[0];

        // Count current cards across all owned zones (including attached banners)
        let mut wound_count_now = 0u32;
        let mut spell_count_now = 0u32;
        let mut aa_count_now = 0u32;
        let mut artifact_count_now = 0u32;
        for card_id in crate::scoring::owned_player_cards(player) {
            if card_id.as_str() == CARD_WOUND {
                wound_count_now += 1;
            }
            if let Some(card_def) = mk_data::cards::get_card(card_id.as_str()) {
                match card_def.card_type {
                    DeedCardType::Spell => spell_count_now += 1,
                    DeedCardType::AdvancedAction => aa_count_now += 1,
                    DeedCardType::Artifact => artifact_count_now += 1,
                    _ => {}
                }
            }
        }

        let wounds_healed = pre.wound_count.saturating_sub(wound_count_now);

        let spells_gained = spell_count_now.saturating_sub(pre.spell_count);
        let aas_gained = aa_count_now.saturating_sub(pre.aa_count);
        let artifacts_gained = artifact_count_now.saturating_sub(pre.artifact_count);

        // Unit changes
        let unit_level_sum_now: u32 = player.units.iter().map(|u| u.level as u32).sum();
        let unit_levels_gained = unit_level_sum_now.saturating_sub(pre.unit_level_sum);
        let units_recruited = player.units.len().saturating_sub(pre.unit_count) as u32;
        // Detect dismissed wounded units (unit count stayed same or decreased but new units appeared)
        let wounded_now = player.units.iter().filter(|u| u.wounded).count();
        let wounded_dismissed = pre.wounded_unit_count.saturating_sub(wounded_now) as u32;

        // Crystal cost
        let crystals_now =
            player.crystals.red + player.crystals.blue + player.crystals.green + player.crystals.white;
        let crystals_spent = pre.crystals_total.saturating_sub(crystals_now) as i32;

        // Influence tracking
        let influence_generated = player
            .influence_points
            .saturating_sub(pre.influence_points)
            // Also count influence already spent (it was generated then consumed)
            + wounds_healed * 3 // approximate: healing costs vary by site
            + spells_gained * 7
            + aas_gained * 6;
        // Note: this is approximate — actual costs depend on site type and reputation.
        // For the score, what matters is the purchases, not the exact influence generated.

        // Cards spent = cards moved from hand to play area during commerce
        let cards_spent = player.play_area.len().saturating_sub(pre.play_area_size) as u32;

        // Wasted influence = influence remaining that wasn't spent on anything
        let made_purchases =
            wounds_healed > 0 || spells_gained > 0 || aas_gained > 0 || artifacts_gained > 0 || units_recruited > 0;
        let influence_remaining = player.influence_points;
        let wasted = if made_purchases {
            influence_remaining
        } else {
            0 // Don't penalize wasted influence if nothing was bought
        };

        // Always penalize cards spent (prefer fewer cards for same purchases)
        let card_efficiency_penalty = cards_spent as f64 * w.card_spent;
        // If no purchases at all, add heavy extra penalty (don't play cards for nothing)
        let cards_wasted_penalty = if made_purchases {
            0.0
        } else {
            cards_spent as f64 * 80.0
        };

        let total = wounds_healed as f64 * w.wound_healed
            + spells_gained as f64 * w.spell_gained
            + aas_gained as f64 * w.aa_gained
            + artifacts_gained as f64 * w.artifact_gained
            + unit_levels_gained as f64 * w.unit_recruited_per_level
            + wounded_dismissed as f64 * w.unit_dismissed_wounded
            - wasted as f64 * w.influence_wasted
            - crystals_spent.max(0) as f64 * w.crystal_spent
            - card_efficiency_penalty
            - cards_wasted_penalty;

        Self {
            wounds_healed,
            spells_gained,
            aas_gained,
            artifacts_gained,
            units_recruited,
            influence_generated,
            total,
        }
    }
}

// =============================================================================
// State helpers
// =============================================================================

/// Commerce interaction is terminal when:
/// - IS_INTERACTING is no longer set (EndTurn clears it)
/// - No legal actions remain
/// - Game has ended
/// - Combat has started (e.g., BurnMonastery)
fn is_commerce_terminal(state: &GameState, num_actions: usize) -> bool {
    if num_actions == 0 || state.game_ended {
        return true;
    }
    // If IS_INTERACTING is cleared, the interaction has ended
    if !state.players[0]
        .flags
        .contains(PlayerFlags::IS_INTERACTING)
    {
        return true;
    }
    // If combat started (e.g., BurnMonastery), stop commerce search
    if state.combat.is_some() {
        return true;
    }
    false
}

/// Filter out non-commerce actions (BurnMonastery starts combat; AssignBanner is a
/// persistent strategic assignment that the commerce oracle does not value).
fn filter_commerce_actions(actions: &LegalActionSet) -> LegalActionSet {
    let filtered: Vec<LegalAction> = actions
        .actions
        .iter()
        .filter(|a| !matches!(a, LegalAction::BurnMonastery | LegalAction::AssignBanner { .. }))
        .cloned()
        .collect();
    LegalActionSet {
        epoch: actions.epoch,
        player_idx: actions.player_idx,
        actions: filtered,
    }
}

fn step(state: &GameState, action: &LegalAction) -> Option<(GameState, LegalActionSet)> {
    let mut child = state.clone();
    let mut undo = UndoStack::new_checkpoint_tracker();
    let epoch = child.action_epoch;
    match apply_legal_action(&mut child, &mut undo, 0, action, epoch) {
        Ok(ApplyResult { .. }) => {
            let actions = enumerate_legal_actions(&child, 0);
            Some((child, filter_commerce_actions(&actions)))
        }
        Err(_) => None,
    }
}

// =============================================================================
// Transposition table
// =============================================================================

fn commerce_state_hash(state: &GameState) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    let p = &state.players[0];

    // Hand (sorted — card play order doesn't matter for outcome)
    let mut hand: Vec<&str> = p.hand.iter().map(|c| c.as_str()).collect();
    hand.sort_unstable();
    for card in &hand {
        card.hash(&mut h);
    }

    // Influence accumulated & current reputation (affects recruit/Heroes/Thugs costs)
    p.influence_points.hash(&mut h);
    p.healing_points.hash(&mut h);
    p.reputation.hash(&mut h);

    // Wounds in hand (relevant for healing)
    let wounds_in_hand = p.hand.iter().filter(|c| c.as_str() == CARD_WOUND).count();
    wounds_in_hand.hash(&mut h);

    // Crystals (may be spent for powered plays)
    p.crystals.red.hash(&mut h);
    p.crystals.blue.hash(&mut h);
    p.crystals.green.hash(&mut h);
    p.crystals.white.hash(&mut h);

    // Mana tokens (sorted for order independence)
    let mut tokens: Vec<(u8, u8)> = p
        .pure_mana
        .iter()
        .map(|t| (t.color as u8, t.source as u8))
        .collect();
    tokens.sort_unstable();
    tokens.hash(&mut h);

    // Source dice state and allowance (relevant for powered card plays and BuySpell)
    for die in &state.source.dice {
        (die.color as u8).hash(&mut h);
        die.is_depleted.hash(&mut h);
        die.taken_by_player_id.is_some().hash(&mut h);
    }
    crate::mana::source_dice_budget(state, 0).hash(&mut h);
    p.tactic_state.mana_steal_used_this_turn.hash(&mut h);
    p.tactic_state
        .stored_mana_die
        .as_ref()
        .map(|stored| (stored.die_id.as_str(), stored.color as u8))
        .hash(&mut h);

    // Units (relevant for recruitment, activation, ready/spent, & healing decisions)
    p.units.len().hash(&mut h);
    for unit in &p.units {
        (unit.state as u8).hash(&mut h);
        unit.wounded.hash(&mut h);
        unit.poisoned.hash(&mut h);
        unit.unit_id.as_str().hash(&mut h);
    }
    // Distinguish Bonds of Loyalty slot occupancy so normal vs Bonds recruitment
    // states never collide in the transposition table.
    p.bonds_of_loyalty_unit_instance_id
        .as_ref()
        .and_then(|id| p.units.iter().find(|u| u.instance_id == *id))
        .map(|u| u.unit_id.as_str())
        .hash(&mut h);

    // Attached banners (relevant for pre-attached Banner of Courage activation)
    p.attached_banners.len().hash(&mut h);
    for banner in &p.attached_banners {
        banner.banner_id.as_str().hash(&mut h);
        banner.unit_instance_id.as_str().hash(&mut h);
        banner.is_used_this_round.hash(&mut h);
    }

    // Unit offer (what's available to recruit)
    for unit_id in &state.offers.units {
        unit_id.as_str().hash(&mut h);
    }

    // Flags relevant to commerce
    p.flags
        .contains(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN)
        .hash(&mut h);
    p.flags
        .contains(PlayerFlags::REPUTATION_BONUS_APPLIED_THIS_TURN)
        .hash(&mut h);

    // Pending choice
    p.pending.has_active().hash(&mut h);

    // Master of Chaos wheel state (free rotate / current color)
    p.master_of_chaos_state
        .as_ref()
        .map(|m| (m.position as u8, m.free_rotate_available))
        .hash(&mut h);

    // Flipped skills (e.g. Arcane Disguise flip-back before re-use)
    let mut flipped: Vec<&str> = p
        .skill_flip_state
        .flipped_skills
        .iter()
        .map(mk_types::ids::SkillId::as_str)
        .collect();
    flipped.sort_unstable();
    flipped.hash(&mut h);

    // Active modifiers (include RecruitDiscount and RecruitmentBonus entries in order
    // so states with equal modifier counts but different bonuses cannot collide).
    state.active_modifiers.len().hash(&mut h);
    for m in crate::modifiers::modifiers_for_in_state(
        state,
        crate::modifiers::ModifierTarget::Player(&p.id),
    ) {
        match m.effect {
            ModifierEffect::RecruitDiscount {
                discount,
                reputation_change,
            } => {
                0u8.hash(&mut h);
                (discount, reputation_change).hash(&mut h);
            }
            ModifierEffect::RecruitmentBonus {
                reputation_per_recruit,
                fame_per_recruit,
            } => {
                1u8.hash(&mut h);
                (reputation_per_recruit, fame_per_recruit).hash(&mut h);
            }
            _ => {}
        }
    }

    h.finish()
}

// =============================================================================
// Action ordering (influence-generating actions first, EndTurn last)
// =============================================================================

fn action_priority(action: &LegalAction) -> u32 {
    match action {
        // Influence-generating card plays first
        LegalAction::PlayCardPowered { .. } => 0,
        LegalAction::PlayCardBasic { .. } => 1,
        LegalAction::PlayCardSideways { .. } => 2,
        // Unit abilities (may generate influence)
        LegalAction::ActivateUnit { .. } => 3,
        LegalAction::DiscardFactionTokenForBonus { .. } => 3,
        // Commerce purchases
        LegalAction::InteractSite { .. }
        | LegalAction::HealUnitAtSite { .. }
        | LegalAction::SpendHealingOnHero
        | LegalAction::SpendHealingOnUnit { .. } => 4,
        LegalAction::BuySpell { .. } => 5,
        LegalAction::LearnAdvancedAction { .. } => 5,
        LegalAction::RecruitUnit { .. } => 5,
        LegalAction::BuyCityAdvancedAction { .. } => 5,
        LegalAction::BuyCityAdvancedActionFromDeck => 5,
        LegalAction::BuyLearningAdvancedAction { .. } => 5,
        LegalAction::BuyArtifact => 5,
        LegalAction::AddEliteToOffer | LegalAction::AddRegularUnitToOffer => 6,
        // Choices/selections
        LegalAction::ResolveChoice { .. } => 7,
        LegalAction::SubsetSelect { .. } => 7,
        LegalAction::SubsetConfirm => 7,
        // Free start-of-turn MoC rotation before skill activation
        LegalAction::RotateMasterOfChaosFree => 7,
        // Use or flip back skill (might enable influence or IgnoreReputation)
        LegalAction::FlipSkillBack { .. } => 7,
        LegalAction::UseSkill { .. } => 8,
        // EndTurn last
        LegalAction::EndTurn => 30,
        _ => 15,
    }
}

// =============================================================================
// Greedy seeding
// =============================================================================

fn action_weight(action: &LegalAction) -> u32 {
    match action {
        // Heavily favor commerce purchases
        LegalAction::InteractSite { .. }
        | LegalAction::HealUnitAtSite { .. }
        | LegalAction::SpendHealingOnHero
        | LegalAction::SpendHealingOnUnit { .. } => 20,
        LegalAction::BuySpell { .. } => 15,
        LegalAction::LearnAdvancedAction { .. } => 15,
        LegalAction::RecruitUnit { .. } => 15,
        LegalAction::BuyCityAdvancedAction { .. } => 15,
        LegalAction::BuyCityAdvancedActionFromDeck => 15,
        LegalAction::BuyLearningAdvancedAction { .. } => 15,
        LegalAction::BuyArtifact => 15,
        LegalAction::AddEliteToOffer | LegalAction::AddRegularUnitToOffer => 10,
        // Card plays for influence
        LegalAction::PlayCardPowered { .. } => 12,
        LegalAction::PlayCardBasic { .. } => 10,
        LegalAction::PlayCardSideways { .. } => 8,
        LegalAction::ActivateUnit { .. } => 8,
        LegalAction::RotateMasterOfChaosFree => 8,
        LegalAction::FlipSkillBack { .. } => 5,
        LegalAction::UseSkill { .. } => 8,
        LegalAction::DiscardFactionTokenForBonus { .. } => 8,
        // Choices
        LegalAction::ResolveChoice { .. } => 10,
        LegalAction::SubsetSelect { .. } => 10,
        LegalAction::SubsetConfirm => 10,
        // EndTurn (low weight — try to buy things first)
        LegalAction::EndTurn => 2,
        _ => 5,
    }
}

fn heuristic_pick<'a>(actions: &'a LegalActionSet, rng: &mut u32) -> &'a LegalAction {
    let weights: Vec<u32> = actions.actions.iter().map(action_weight).collect();
    let total: u32 = weights.iter().sum();
    if total == 0 {
        return &actions.actions[0];
    }

    *rng = rng.wrapping_mul(1664525).wrapping_add(1013904223);
    let roll = (*rng >> 8) % total;

    let mut cumulative = 0;
    for (i, &w) in weights.iter().enumerate() {
        cumulative += w;
        if roll < cumulative {
            return &actions.actions[i];
        }
    }

    actions.actions.last().unwrap()
}

fn rollout(
    state: &GameState,
    actions: &LegalActionSet,
    pre: &PreCommerceSnapshot,
    rng: &mut u32,
    weights: &CommerceEvalWeights,
) -> (CommerceScore, Vec<LegalAction>) {
    let mut current_state = state.clone();
    let mut current_actions = actions.clone();
    let mut path = Vec::new();

    loop {
        if is_commerce_terminal(&current_state, current_actions.actions.len()) {
            break;
        }
        let action = heuristic_pick(&current_actions, rng);
        // Evaluate BEFORE EndTurn so play_area/influence state is intact
        if matches!(action, LegalAction::EndTurn) {
            path.push(action.clone());
            break;
        }
        path.push(action.clone());
        if let Some((next_state, next_actions)) = step(&current_state, action) {
            current_state = next_state;
            current_actions = next_actions;
        } else {
            break;
        }
    }

    (
        CommerceScore::evaluate(pre, &current_state, weights),
        path,
    )
}

fn greedy_seed(
    state: &GameState,
    actions: &LegalActionSet,
    pre: &PreCommerceSnapshot,
    num_rollouts: u32,
    weights: &CommerceEvalWeights,
) -> Option<(CommerceScore, Vec<LegalAction>)> {
    let mut best: Option<(CommerceScore, Vec<LegalAction>)> = None;
    let mut rng = 12345u32;

    for _ in 0..num_rollouts {
        let (score, path) = rollout(state, actions, pre, &mut rng, weights);
        if best.as_ref().is_none_or(|(b, _)| score.total > b.total) {
            best = Some((score, path));
        }
    }
    best
}

// =============================================================================
// DFS
// =============================================================================

struct DfsStats {
    nodes_visited: u64,
    transpositions: u64,
    best_score: Option<CommerceScore>,
    best_path: Vec<LegalAction>,
    seen: HashSet<u64>,
}

impl DfsStats {
    fn new() -> Self {
        Self {
            nodes_visited: 0,
            transpositions: 0,
            best_score: None,
            best_path: Vec::new(),
            seen: HashSet::new(),
        }
    }
}

fn dfs(
    state: &GameState,
    action_set: &LegalActionSet,
    stats: &mut DfsStats,
    node_limit: u64,
    pre: &PreCommerceSnapshot,
    path: &mut Vec<LegalAction>,
    weights: &CommerceEvalWeights,
) {
    if stats.nodes_visited >= node_limit {
        return;
    }
    stats.nodes_visited += 1;

    let num_actions = action_set.actions.len();

    if is_commerce_terminal(state, num_actions) {
        let score = CommerceScore::evaluate(pre, state, weights);
        let is_best = stats
            .best_score
            .map(|b| score.total > b.total)
            .unwrap_or(true);
        if is_best {
            stats.best_score = Some(score);
            stats.best_path = path.clone();
        }
        return;
    }

    // Transposition check.
    let state_hash = commerce_state_hash(state);
    if !stats.seen.insert(state_hash) {
        stats.transpositions += 1;
        return;
    }

    // Sort actions: influence-generating first, EndTurn last.
    let mut sorted_actions: Vec<&LegalAction> = action_set.actions.iter().collect();
    sorted_actions.sort_by_key(|a| action_priority(a));

    for action in sorted_actions {
        if stats.nodes_visited >= node_limit {
            return;
        }
        // Evaluate BEFORE EndTurn so play_area and influence are still intact.
        // EndTurn clears play_area and resets influence, which breaks cards_spent
        // detection in the evaluation function.
        if matches!(action, LegalAction::EndTurn) {
            let score = CommerceScore::evaluate(pre, state, weights);
            path.push(action.clone());
            let is_best = stats
                .best_score
                .map(|b| score.total > b.total)
                .unwrap_or(true);
            if is_best {
                stats.best_score = Some(score);
                stats.best_path = path.clone();
            }
            path.pop();
            continue;
        }
        if let Some((child_state, child_actions)) = step(state, action) {
            path.push(action.clone());
            dfs(
                &child_state,
                &child_actions,
                stats,
                node_limit,
                pre,
                path,
                weights,
            );
            path.pop();
        }
    }
}

// =============================================================================
// Tests
// =============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use mk_data::cards::{CARD_DETERMINATION, CARD_MARCH, CARD_RAGE, CARD_THREATEN};
    use mk_data::tactics::TACTIC_EARLY_BIRD;
    use mk_data::units::{
        UNIT_HERBALIST, UNIT_ILLUSIONISTS, UNIT_PEASANTS, UNIT_SHOCKTROOPS, UNIT_UTEM_GUARDSMEN,
        UNIT_UTEM_SWORDSMEN,
    };
    use crate::setup::{create_solo_game, place_initial_tiles};
    use mk_types::enums::Hero;
    use mk_types::hex::HexCoord;
    use mk_types::ids::CardId;

    #[test]
    fn commerce_search_at_village_with_wounds() {
        let mut state = create_solo_game(42, Hero::Arythea);
        place_initial_tiles(&mut state);

        // Find a village hex
        let village_hex = state
            .map
            .hexes
            .iter()
            .find(|(_, hex)| {
                hex.site
                    .as_ref()
                    .map(|s| {
                        s.site_type == mk_types::enums::SiteType::Village && !s.is_conquered
                    })
                    .unwrap_or(false)
            })
            .map(|(key, _)| key.clone());

        if let Some(hex_key) = village_hex {
            let parts: Vec<i32> = hex_key.split(',').map(|s| s.parse().unwrap()).collect();
            state.players[0].position = Some(HexCoord::new(parts[0], parts[1]));

            // Add wounds to hand
            state.players[0].hand.push(CardId::from(CARD_WOUND));
            state.players[0].hand.push(CardId::from(CARD_WOUND));

            // Set interacting flag
            state.players[0]
                .flags
                .insert(PlayerFlags::IS_INTERACTING);

            let config = CommerceSearchConfig {
                node_limit: 100_000,
                ..CommerceSearchConfig::default()
            };
            let result = search_commerce(&state, &config);

            assert!(
                result.nodes_visited > 0,
                "Search should visit at least one node"
            );
            // With wounds in hand and influence from sideways plays,
            // the oracle should find a healing sequence
            if result.score > 0.0 {
                assert!(result.wounds_healed > 0, "Should heal at least one wound");
            }
        }
    }

    #[test]
    fn commerce_search_no_interaction_returns_empty() {
        let mut state = create_solo_game(42, Hero::Arythea);
        place_initial_tiles(&mut state);

        // NOT interacting — search should return immediately
        let config = CommerceSearchConfig::default();
        let result = search_commerce(&state, &config);

        assert_eq!(result.score, 0.0);
        assert!(result.actions.is_empty());
    }

    #[test]
    fn commerce_search_default_config() {
        let config = CommerceSearchConfig::default();
        assert_eq!(config.node_limit, 1_000_000);
        assert_eq!(config.seed_rollouts, 200);
        assert!(config.eval_weights.wound_healed > 0.0);
    }

    /// Reproduce the replay scenario: Norowas at a village with no wounds in hand,
    /// units in offer cost 6 each, and player can only generate ~4 influence.
    /// Oracle should NOT play cards since nothing can be purchased.
    #[test]
    fn commerce_search_village_no_affordable_purchases() {
        use mk_types::enums::SiteType;
        use mk_types::ids::{TacticId, UnitId};

        let mut state = create_solo_game(4, Hero::Norowas);
        place_initial_tiles(&mut state);

        // Find a village hex
        let village_hex = state
            .map
            .hexes
            .iter()
            .find(|(_, hex)| {
                hex.site
                    .as_ref()
                    .map(|s| s.site_type == SiteType::Village && !s.is_conquered)
                    .unwrap_or(false)
            })
            .map(|(key, _)| key.clone());

        let hex_key = village_hex.expect("Should have a village");
        let parts: Vec<i32> = hex_key.split(',').map(|s| s.parse().unwrap()).collect();
        state.players[0].position = Some(HexCoord::new(parts[0], parts[1]));

        // Set up hand: only non-wound cards (rage, determination)
        state.players[0].hand.clear();
        state.players[0].hand.push(CardId::from(CARD_RAGE));
        state.players[0].hand.push(CardId::from(CARD_DETERMINATION));

        // Set reputation to 3 (+1 influence bonus)
        state.players[0].reputation = 3;

        // Set unit offer to expensive units (cost 6 each)
        state.offers.units.clear();
        state.offers.units.push(UnitId::from(UNIT_UTEM_SWORDSMEN));
        state.offers.units.push(UnitId::from(UNIT_SHOCKTROOPS));

        // Player already has 2 units and 2 command tokens — no room for more
        state.players[0].command_tokens = 2;

        // Simulate mid-turn: tactic already selected, action already taken
        state.players[0].selected_tactic = Some(TacticId::from(TACTIC_EARLY_BIRD));
        state.players[0]
            .flags
            .insert(PlayerFlags::IS_INTERACTING);
        state.players[0]
            .flags
            .insert(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);
        state.players[0]
            .flags
            .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);

        let config = CommerceSearchConfig {
            node_limit: 100_000,
            ..CommerceSearchConfig::default()
        };
        let result = search_commerce(&state, &config);

        eprintln!("Score: {}", result.score);
        eprintln!("Actions: {:?}", result.actions);
        eprintln!("Wounds healed: {}", result.wounds_healed);
        eprintln!("Spells gained: {}", result.spells_gained);
        eprintln!("AAs gained: {}", result.aas_gained);
        eprintln!("Units recruited: {}", result.units_recruited);
        eprintln!("Nodes visited: {}", result.nodes_visited);

        // Oracle should find that nothing useful can be purchased
        // and should NOT play any cards (score should be 0 or the actions
        // should be just EndTurn)
        assert!(
            result.score <= 0.0,
            "Score should be <= 0 when nothing can be purchased, got {}",
            result.score
        );
        // No card plays should appear in the optimal sequence
        let card_plays = result.actions.iter().filter(|a| {
            matches!(
                a,
                LegalAction::PlayCardBasic { .. }
                    | LegalAction::PlayCardPowered { .. }
                    | LegalAction::PlayCardSideways { .. }
            )
        }).count();
        assert_eq!(
            card_plays, 0,
            "Should not play cards when nothing can be purchased"
        );
    }

    /// The oracle should prefer playing Threaten basic (2 influence) over
    /// Threaten sideways (1 influence) + another card sideways (1 influence)
    /// when both paths achieve the same purchase.
    #[test]
    fn commerce_search_prefers_fewer_cards() {
        use mk_types::enums::SiteType;
        use mk_types::ids::{TacticId, UnitId};

        let mut state = create_solo_game(42, Hero::Norowas);
        place_initial_tiles(&mut state);

        // Find a village hex
        let village_hex = state
            .map
            .hexes
            .iter()
            .find(|(_, hex)| {
                hex.site
                    .as_ref()
                    .map(|s| s.site_type == SiteType::Village && !s.is_conquered)
                    .unwrap_or(false)
            })
            .map(|(key, _)| key.clone());

        let hex_key = village_hex.expect("Should have a village");
        let parts: Vec<i32> = hex_key.split(',').map(|s| s.parse().unwrap()).collect();
        state.players[0].position = Some(HexCoord::new(parts[0], parts[1]));

        // Hand: threaten + rage (both can be played sideways for 1 influence each,
        // but threaten basic gives 2 influence)
        state.players[0].hand.clear();
        state.players[0].hand.push(CardId::from(CARD_THREATEN));
        state.players[0].hand.push(CardId::from(CARD_RAGE));

        // Rep 1 gives +0 bonus, so we need exactly the card influence
        // Herbalist costs 3 influence
        // Path A: threaten basic (2) + rage sideways (1) = 3 influence, 2 cards
        // Path B: threaten sideways (1) + rage sideways (1) = 2 influence, not enough
        // So both paths need 2 cards, but let's adjust:
        // Rep 2 gives +1 bonus
        // Path A: threaten basic (2) + rep (1) = 3, only 1 card played
        // Path B: threaten sideways (1) + rage sideways (1) + rep (1) = 3, 2 cards played
        state.players[0].reputation = 2;

        // Offer a cheap unit
        state.offers.units.clear();
        state.offers.units.push(UnitId::from(UNIT_HERBALIST));

        // Give enough command tokens to recruit
        state.players[0].command_tokens = 3;

        // Mid-turn state
        state.players[0].selected_tactic = Some(TacticId::from(TACTIC_EARLY_BIRD));
        state.players[0]
            .flags
            .insert(PlayerFlags::IS_INTERACTING);
        state.players[0]
            .flags
            .insert(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);
        state.players[0]
            .flags
            .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);

        let config = CommerceSearchConfig {
            node_limit: 100_000,
            ..CommerceSearchConfig::default()
        };
        let result = search_commerce(&state, &config);

        eprintln!("Score: {}", result.score);
        eprintln!("Actions: {:?}", result.actions);
        eprintln!("Units recruited: {}", result.units_recruited);

        // Should recruit the herbalist
        assert!(
            result.units_recruited > 0,
            "Should recruit the herbalist"
        );

        // Should use threaten basic (2 influence) not sideways (1 influence)
        // to minimize cards played
        let sideways_plays = result.actions.iter().filter(|a| {
            matches!(a, LegalAction::PlayCardSideways { card_id, .. } if card_id.as_str() == CARD_THREATEN)
        }).count();
        assert_eq!(
            sideways_plays, 0,
            "Should play threaten basic (2 influence), not sideways (1 influence)"
        );

        let card_plays = result.actions.iter().filter(|a| {
            matches!(
                a,
                LegalAction::PlayCardBasic { .. }
                    | LegalAction::PlayCardPowered { .. }
                    | LegalAction::PlayCardSideways { .. }
            )
        }).count();
        assert!(
            card_plays <= 1,
            "Should use at most 1 card to recruit herbalist (threaten basic + rep bonus), got {}",
            card_plays
        );
    }

    #[test]
    fn commerce_score_counts_attached_banners_as_owned_artifacts() {
        use mk_data::cards::{CARD_BANNER_OF_COURAGE, CARD_BANNER_OF_GLORY};
        use mk_types::ids::{CardId, UnitId, UnitInstanceId};
        use mk_types::state::{BannerAttachment, PlayerUnit};
        use mk_types::enums::UnitState;

        const UNIT_0: &str = "unit_0";

        let mut state = create_solo_game(42, Hero::Arythea);
        place_initial_tiles(&mut state);
        state.round_phase = mk_types::enums::RoundPhase::PlayerTurns;
        state.players[0].hand = vec![CardId::from(CARD_BANNER_OF_COURAGE)];
        state.players[0].deck.clear();
        state.players[0].discard.clear();
        state.players[0].play_area.clear();
        state.players[0].units.push(PlayerUnit {
            instance_id: UnitInstanceId::from(UNIT_0),
            unit_id: UnitId::from(UNIT_PEASANTS),
            level: 1,
            state: UnitState::Ready,
            wounded: false,
            poisoned: false,
            used_resistance_this_combat: false,
            used_ability_indices: Vec::new(),
            mana_token: None,
        });

        let pre = PreCommerceSnapshot::from_state(&state);
        assert_eq!(pre.artifact_count, 1);

        // Assigning the banner moves it out of hand into attached_banners (not play_area).
        let mut undo = crate::undo::UndoStack::new();
        let epoch = state.action_epoch;
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::AssignBanner {
                hand_index: 0,
                card_id: CardId::from(CARD_BANNER_OF_COURAGE),
                unit_instance_id: UnitInstanceId::from(UNIT_0),
            },
            epoch,
        )
        .unwrap();
        assert_eq!(state.players[0].attached_banners.len(), 1);
        assert!(state.players[0].play_area.is_empty());

        // Fresh baseline taken with banner already attached must count it (0 gained before acquisition).
        let pre_attached = PreCommerceSnapshot::from_state(&state);
        assert_eq!(pre_attached.artifact_count, 1);
        let baseline_score =
            CommerceScore::evaluate(&pre_attached, &state, &CommerceEvalWeights::default());
        assert_eq!(baseline_score.artifacts_gained, 0);

        // Acquiring a second artifact after assigning the banner must report +1 gained against both baselines.
        state.players[0].deck.push(CardId::from(CARD_BANNER_OF_GLORY));
        let score_from_hand = CommerceScore::evaluate(&pre, &state, &CommerceEvalWeights::default());
        assert_eq!(score_from_hand.artifacts_gained, 1);
        let score_from_attached =
            CommerceScore::evaluate(&pre_attached, &state, &CommerceEvalWeights::default());
        assert_eq!(score_from_attached.artifacts_gained, 1);

        // Temporary Mysterious Box in both play_area and attached_banners counts once.
        state.players[0].attached_banners.push(BannerAttachment {
            banner_id: CardId::from(mk_data::cards::CARD_MYSTERIOUS_BOX),
            unit_instance_id: UnitInstanceId::from(UNIT_0),
            is_used_this_round: false,
        });
        state.players[0]
            .play_area
            .push(CardId::from(mk_data::cards::CARD_MYSTERIOUS_BOX));
        let score_with_box =
            CommerceScore::evaluate(&pre_attached, &state, &CommerceEvalWeights::default());
        assert_eq!(score_with_box.artifacts_gained, 2);
    }

    #[test]
    fn commerce_search_does_not_emit_spurious_assign_banner() {
        use mk_data::cards::{CARD_BANNER_OF_COURAGE, CARD_BANNER_OF_FEAR, CARD_BANNER_OF_GLORY};
        use mk_types::enums::{SiteType, UnitState};
        use mk_types::ids::{CardId, UnitId, UnitInstanceId};
        use mk_types::state::{BannerAttachment, PlayerUnit};

        const UNIT_0: &str = "unit_0";

        let mut state = create_solo_game(42, Hero::Arythea);
        place_initial_tiles(&mut state);
        state.round_phase = mk_types::enums::RoundPhase::PlayerTurns;

        let village_coord = state
            .map
            .hexes
            .values()
            .find(|hex| {
                hex.site
                    .as_ref()
                    .is_some_and(|s| s.site_type == SiteType::Village && !s.is_conquered)
            })
            .expect("starting tiles should contain a village")
            .coord;
        state.players[0].position = Some(village_coord);
        state.players[0].reputation = 0;
        state.players[0].command_tokens = 1;
        state.players[0].deck = vec![CardId::from(CARD_MARCH)];
        state.players[0].hand = vec![CardId::from(CARD_BANNER_OF_FEAR)];
        state.players[0].units.push(PlayerUnit {
            instance_id: UnitInstanceId::from(UNIT_0),
            unit_id: UnitId::from(UNIT_UTEM_GUARDSMEN),
            level: 2,
            state: UnitState::Ready,
            wounded: false,
            poisoned: false,
            used_resistance_this_combat: false,
            used_ability_indices: Vec::new(),
            mana_token: None,
        });
        state.players[0].attached_banners.push(BannerAttachment {
            banner_id: CardId::from(CARD_BANNER_OF_GLORY),
            unit_instance_id: UnitInstanceId::from(UNIT_0),
            is_used_this_round: false,
        });
        state.offers.units = vec![UnitId::from(UNIT_UTEM_SWORDSMEN)];
        state.players[0].flags.insert(
            PlayerFlags::IS_INTERACTING
                | PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN
                | PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN,
        );

        let root_legal = enumerate_legal_actions(&state, 0);
        assert!(
            root_legal
                .actions
                .iter()
                .any(|a| matches!(a, LegalAction::AssignBanner { .. })),
            "Fixture must actually offer AssignBanner at root: {:?}",
            root_legal.actions
        );

        let result_dfs = search_commerce(
            &state,
            &CommerceSearchConfig {
                seed_rollouts: 0,
                ..CommerceSearchConfig::default()
            },
        );
        assert_eq!(
            result_dfs.actions,
            vec![LegalAction::EndTurn],
            "commerce search DFS must not emit spurious AssignBanner actions"
        );

        // Also check greedy rollouts with a sideways-playable banner (Banner of Courage).
        state.players[0].hand = vec![CardId::from(CARD_BANNER_OF_COURAGE)];
        let result_seeded = search_commerce(&state, &CommerceSearchConfig::default());
        assert_eq!(
            result_seeded.actions,
            vec![LegalAction::EndTurn],
            "commerce search with greedy rollouts must not emit spurious AssignBanner actions"
        );
    }

    #[test]
    fn commerce_search_uses_pre_attached_banner_of_courage_without_hash_pruning() {
        use mk_data::cards::{CARD_BANNER_OF_COURAGE, CARD_WOUND};
        use mk_types::enums::{SiteType, UnitState};
        use mk_types::ids::{CardId, UnitId, UnitInstanceId};
        use mk_types::state::{BannerAttachment, PlayerUnit};

        const UNIT_0: &str = "unit_0";

        let mut state = create_solo_game(42, Hero::Arythea);
        place_initial_tiles(&mut state);
        state.round_phase = mk_types::enums::RoundPhase::PlayerTurns;

        let village_coord = state
            .map
            .hexes
            .values()
            .find(|hex| {
                hex.site
                    .as_ref()
                    .is_some_and(|s| s.site_type == SiteType::Village && !s.is_conquered)
            })
            .expect("starting tiles should contain a village")
            .coord;
        state.players[0].position = Some(village_coord);
        state.players[0].reputation = 0;
        state.players[0].command_tokens = 1;
        state.players[0].deck = vec![CardId::from(CARD_MARCH)];
        state.players[0].hand = vec![CardId::from(CARD_WOUND)];
        state.players[0].units.push(PlayerUnit {
            instance_id: UnitInstanceId::from(UNIT_0),
            unit_id: UnitId::from(UNIT_ILLUSIONISTS),
            level: 2,
            state: UnitState::Spent,
            wounded: false,
            poisoned: false,
            used_resistance_this_combat: false,
            used_ability_indices: Vec::new(),
            mana_token: None,
        });
        state.players[0].attached_banners.push(BannerAttachment {
            banner_id: CardId::from(CARD_BANNER_OF_COURAGE),
            unit_instance_id: UnitInstanceId::from(UNIT_0),
            is_used_this_round: false,
        });
        state.offers.units.clear();
        state.players[0].flags.insert(
            PlayerFlags::IS_INTERACTING
                | PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN
                | PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN,
        );

        let result = search_commerce(
            &state,
            &CommerceSearchConfig {
                seed_rollouts: 0,
                ..CommerceSearchConfig::default()
            },
        );
        assert_eq!(
            result.wounds_healed, 1,
            "DFS should ready spent Illusionists with Banner of Courage to heal the wound: {:?}",
            result.actions
        );
        assert!(
            result
                .actions
                .iter()
                .any(|a| matches!(a, LegalAction::UseBannerCourage { .. })),
            "Expected UseBannerCourage in optimal path, got {:?}",
            result.actions
        );
    }

    #[test]
    fn commerce_search_hashes_flipped_skills_and_flips_back_arcane_disguise() {
        use mk_data::cards::CARD_WOUND;
        use mk_data::skills::SKILL_KRANG_ARCANE_DISGUISE;
        use mk_types::enums::SiteType;
        use mk_types::ids::{CardId, SkillId};

        let mut state = create_solo_game(42, Hero::Krang);
        place_initial_tiles(&mut state);
        state.round_phase = mk_types::enums::RoundPhase::PlayerTurns;

        let village_coord = state
            .map
            .hexes
            .values()
            .find(|hex| {
                hex.site
                    .as_ref()
                    .is_some_and(|s| s.site_type == SiteType::Village && !s.is_conquered)
            })
            .expect("starting tiles should contain a village")
            .coord;
        state.players[0].position = Some(village_coord);
        state.players[0].reputation = -6; // -5 Influence penalty unless IgnoreReputation activates
        state.players[0].influence_points = 3; // Exactly enough for Village healing (3) once rep is ignored
        state.players[0].deck = vec![CardId::from(CARD_MARCH)];
        state.players[0].hand = vec![CardId::from(CARD_WOUND)];
        state.players[0]
            .skills
            .push(SkillId::from(SKILL_KRANG_ARCANE_DISGUISE));
        state.players[0]
            .skill_flip_state
            .flipped_skills
            .push(SkillId::from(SKILL_KRANG_ARCANE_DISGUISE));
        state.players[0].crystals.green = 1;
        state.players[0].pure_mana.clear();
        state.source.dice.clear();
        state.offers.units.clear();
        state.players[0].flags.insert(
            PlayerFlags::IS_INTERACTING
                | PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN
                | PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN,
        );

        let hash_flipped = commerce_state_hash(&state);
        let mut unflipped = state.clone();
        unflipped.players[0].skill_flip_state.flipped_skills.clear();
        let hash_unflipped = commerce_state_hash(&unflipped);
        assert_ne!(
            hash_flipped, hash_unflipped,
            "commerce_state_hash must distinguish flipped_skills state"
        );

        // Without affordable green mana to flip back Arcane Disguise, reputation -6 blocks Village healing.
        let mut unaffordable = state.clone();
        unaffordable.players[0].crystals.green = 0;
        let blocked = search_commerce(
            &unaffordable,
            &CommerceSearchConfig {
                seed_rollouts: 0,
                ..CommerceSearchConfig::default()
            },
        );
        assert_eq!(blocked.wounds_healed, 0);

        // With 1 green crystal, search_commerce flips Arcane Disguise back, activates IgnoreReputation, and heals.
        let result = search_commerce(
            &state,
            &CommerceSearchConfig {
                seed_rollouts: 0,
                ..CommerceSearchConfig::default()
            },
        );
        assert_eq!(
            result.wounds_healed, 1,
            "DFS should flip back Arcane Disguise and use IgnoreReputation to heal wound: {:?}",
            result.actions
        );
        assert!(
            result.actions.iter().any(|a| matches!(
                a,
                LegalAction::FlipSkillBack { skill_id } if skill_id.as_str() == SKILL_KRANG_ARCANE_DISGUISE
            )),
            "Expected FlipSkillBack in optimal commerce path, got {:?}",
            result.actions
        );

        let flip_back = LegalAction::FlipSkillBack {
            skill_id: SkillId::from(SKILL_KRANG_ARCANE_DISGUISE),
        };
        let use_skill = LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_KRANG_ARCANE_DISGUISE),
        };
        assert!(action_priority(&flip_back) < action_priority(&use_skill));
        assert_eq!(action_weight(&flip_back), 5);
    }

    #[test]
    fn commerce_state_hash_distinguishes_bonds_slot_occupancy() {
        const INSTANCE_PEASANTS: &str = "unit_0";
        let mut state = create_solo_game(42, Hero::Norowas);
        place_initial_tiles(&mut state);
        let unit_inst = mk_types::ids::UnitInstanceId::from(INSTANCE_PEASANTS);
        state.players[0].units.push(mk_types::state::PlayerUnit {
            instance_id: unit_inst.clone(),
            unit_id: mk_types::ids::UnitId::from(mk_data::units::UNIT_PEASANTS),
            level: 1,
            state: mk_types::enums::UnitState::Ready,
            wounded: false,
            poisoned: false,
            used_resistance_this_combat: false,
            used_ability_indices: Vec::new(),
            mana_token: None,
        });

        let hash_normal = commerce_state_hash(&state);
        state.players[0].bonds_of_loyalty_unit_instance_id = Some(unit_inst);
        let hash_bonds = commerce_state_hash(&state);
        assert_ne!(
            hash_normal, hash_bonds,
            "commerce_state_hash must distinguish normal-slot vs Bonds-slot occupancy"
        );
    }

    #[test]
    fn commerce_state_hash_distinguishes_recruit_discount_with_equal_modifier_count() {
        const TEST_OTHER_MOD: &str = "test_other";
        const TEST_DISCOUNT_MOD: &str = "test_discount";

        let mut state_other = create_solo_game(42, Hero::Arythea);
        place_initial_tiles(&mut state_other);
        let pid = state_other.players[0].id.clone();
        crate::modifiers::push_modifier(
            &mut state_other,
            0,
            TEST_OTHER_MOD,
            mk_types::modifier::ModifierSource::Card {
                card_id: mk_types::ids::CardId::from(mk_data::cards::CARD_CHARM),
                player_id: pid.clone(),
            },
            mk_types::modifier::ModifierDuration::Turn,
            mk_types::modifier::ModifierScope::SelfScope,
            mk_types::modifier::ModifierEffect::RuleOverride {
                rule: mk_types::modifier::RuleOverride::CannotRecruit,
            },
        );

        let mut state_discount = create_solo_game(42, Hero::Arythea);
        place_initial_tiles(&mut state_discount);
        crate::modifiers::push_modifier(
            &mut state_discount,
            0,
            TEST_DISCOUNT_MOD,
            mk_types::modifier::ModifierSource::Card {
                card_id: mk_types::ids::CardId::from(mk_data::cards::CARD_CHARM),
                player_id: pid.clone(),
            },
            mk_types::modifier::ModifierDuration::Turn,
            mk_types::modifier::ModifierScope::SelfScope,
            mk_types::modifier::ModifierEffect::RecruitDiscount {
                discount: 3,
                reputation_change: 0,
            },
        );

        assert_eq!(state_other.active_modifiers.len(), state_discount.active_modifiers.len());
        assert_ne!(
            commerce_state_hash(&state_other),
            commerce_state_hash(&state_discount),
            "commerce_state_hash must distinguish RecruitDiscount from unrelated modifiers of equal count"
        );

        let mut state_discount_2 = state_discount.clone();
        state_discount_2.active_modifiers[0].effect =
            mk_types::modifier::ModifierEffect::RecruitDiscount {
                discount: 2,
                reputation_change: 0,
            };
        assert_ne!(
            commerce_state_hash(&state_discount),
            commerce_state_hash(&state_discount_2),
            "commerce_state_hash must distinguish different RecruitDiscount values"
        );

        let mut state_bonus = state_discount.clone();
        state_bonus.active_modifiers[0].effect =
            mk_types::modifier::ModifierEffect::RecruitmentBonus {
                reputation_per_recruit: 3,
                fame_per_recruit: 0,
            };
        assert_ne!(
            commerce_state_hash(&state_other),
            commerce_state_hash(&state_bonus),
            "commerce_state_hash must distinguish RecruitmentBonus from unrelated modifiers of equal count"
        );
        assert_ne!(
            commerce_state_hash(&state_discount),
            commerce_state_hash(&state_bonus),
            "commerce_state_hash must distinguish RecruitmentBonus from RecruitDiscount with equal numeric fields"
        );

        let mut state_bonus_diff_fame = state_bonus.clone();
        state_bonus_diff_fame.active_modifiers[0].effect =
            mk_types::modifier::ModifierEffect::RecruitmentBonus {
                reputation_per_recruit: 3,
                fame_per_recruit: 1,
            };
        assert_ne!(
            commerce_state_hash(&state_bonus),
            commerce_state_hash(&state_bonus_diff_fame),
            "commerce_state_hash must distinguish RecruitmentBonus entries differing only in fame_per_recruit"
        );

        let mut state_bonus_diff_rep = state_bonus.clone();
        state_bonus_diff_rep.active_modifiers[0].effect =
            mk_types::modifier::ModifierEffect::RecruitmentBonus {
                reputation_per_recruit: 1,
                fame_per_recruit: 0,
            };
        assert_ne!(
            commerce_state_hash(&state_bonus),
            commerce_state_hash(&state_bonus_diff_rep),
            "commerce_state_hash must distinguish RecruitmentBonus entries differing only in reputation_per_recruit"
        );
    }

    #[test]
    fn commerce_search_preserves_recruit_order_when_reputation_changes_thugs_cost() {
        use mk_data::cards::CARD_HEROIC_TALE;
        use mk_data::units::UNIT_THUGS;
        use mk_types::enums::SiteType;
        use mk_types::ids::UnitId;

        let mut state = create_solo_game(42, Hero::Arythea);
        place_initial_tiles(&mut state);
        state.round_phase = mk_types::enums::RoundPhase::PlayerTurns;
        state.source.dice.clear();

        let village_coord = state
            .map
            .hexes
            .values()
            .find(|hex| {
                hex.site
                    .as_ref()
                    .is_some_and(|s| s.site_type == SiteType::Village && !s.is_conquered)
            })
            .expect("starting tiles should contain a village")
            .coord;
        state.players[0].position = Some(village_coord);
        state.players[0].level = 3; // 2 command slots
        state.players[0].reputation = 1; // +0 modifier; bumping to 2 reverses Thugs to cost 7
        state.players[0].influence_points = 7;
        state.players[0].deck = vec![CardId::from(CARD_MARCH)];
        state.players[0].hand = vec![CardId::from(CARD_HEROIC_TALE)];
        state.offers.units = vec![UnitId::from(UNIT_THUGS), UnitId::from(UNIT_THUGS)];
        state.players[0].flags.insert(
            PlayerFlags::IS_INTERACTING | PlayerFlags::REPUTATION_BONUS_APPLIED_THIS_TURN,
        );

        let result = search_commerce(
            &state,
            &CommerceSearchConfig {
                seed_rollouts: 0,
                ..CommerceSearchConfig::default()
            },
        );
        let recruited_thugs = result
            .actions
            .iter()
            .filter(|a| matches!(a, LegalAction::RecruitUnit { unit_id, .. } if unit_id.as_str() == UNIT_THUGS))
            .count();
        assert_eq!(
            recruited_thugs, 2,
            "DFS must recruit both Thugs: {:?}",
            result.actions
        );
        assert!(
            result.actions.iter().any(|a| matches!(
                a,
                LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_HEROIC_TALE
            )) && !result
                .actions
                .iter()
                .any(|a| matches!(a, LegalAction::ActivateUnit { .. })),
            "DFS must preserve RecruitUnit -> PlayCardBasic(Heroic Tale) -> RecruitUnit (keeping both Thugs Ready) instead of pruning it and activating a Thugs: {:?}",
            result.actions
        );

        let (state_a, _) = step(&state, &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_HEROIC_TALE),
        })
        .and_then(|(s, _)| {
            step(&s, &LegalAction::RecruitUnit {
                unit_id: UnitId::from(UNIT_THUGS),
                offer_index: 0,
                influence_cost: 5,
                use_bonds_of_loyalty: false,
                discount_reputation_penalty: 0,
                mana_color: None,
            })
        })
        .unwrap();
        let (state_b, _) = step(&state, &LegalAction::RecruitUnit {
            unit_id: UnitId::from(UNIT_THUGS),
            offer_index: 0,
            influence_cost: 5,
            use_bonds_of_loyalty: false,
            discount_reputation_penalty: 0,
            mana_color: None,
        })
        .and_then(|(s, _)| {
            step(&s, &LegalAction::PlayCardBasic {
                hand_index: 0,
                card_id: CardId::from(CARD_HEROIC_TALE),
            })
        })
        .unwrap();
        assert_ne!(state_a.players[0].reputation, state_b.players[0].reputation);
        assert_ne!(
            commerce_state_hash(&state_a),
            commerce_state_hash(&state_b),
            "commerce_state_hash must distinguish states differing only in current reputation"
        );
    }
}

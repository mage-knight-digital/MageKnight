//! Volkare entity lifecycle, Deed Deck AI prelude, mana die rolling, and movement primitives (Lost Legion).
//!
//! Volkare is a non-player antagonist stored in `GameState::volkare` rather than
//! `GameState::players` or `DummyPlayer`. When moving, Volkare participates in
//! `turn_order` under `VOLKARE_ACTOR_ID`.

use mk_data::cards::{get_card, CARD_WOUND};
use mk_data::heroes::build_starting_deck_for_expansions;
use mk_data::offers::COMPETITIVE_SPELL_IDS;
use mk_data::pile_helpers::TokenPileStore;
use mk_types::enums::{BasicManaColor, DeedCardType, EnemyColor, Hero, ManaColor, SiteType, TimeOfDay};
use mk_types::hex::{HexCoord, HexDirection};
use mk_types::ids::{CardId, EnemyTokenId, PlayerId, SourceDieId, UnitId};
use mk_types::legal_action::VolkareAttackDecision;
use mk_types::pending::{ActivePending, PendingVolkareAttackChoice};
use mk_types::rng::RngState;
use mk_types::scoring::ExpansionId;
use mk_types::state::{
    GameState, PendingVolkareAttack, PendingVolkareTurn, PlayerFlags, PlayerState,
    VolkareArmyState, VolkareAttackOutcome, VolkareAttackPhase, VolkareCoopOutcome,
    VolkareDirectionTable, VolkareFleeConsequence, VolkareMovementMode, VolkareReturnConfig,
    VolkareState, VolkareTurnStepKind,
};

use crate::action_result::{ApplyError, ApplyResult};

/// Volkare's actor ID in `turn_order`.
pub use mk_types::state::VOLKARE_ACTOR_ID;

/// Check if an actor ID refers to Volkare.
pub fn is_volkare_actor(id: &str) -> bool {
    id == VOLKARE_ACTOR_ID
}

/// Whether undefeated General Volkare's figure currently occupies `coord`.
pub(crate) fn is_volkare_figure_at(state: &GameState, coord: HexCoord) -> bool {
    state
        .volkare
        .as_ref()
        .is_some_and(|v| !v.is_defeated && v.position == Some(coord))
}

/// Whether active, undefeated General Volkare with remaining army troops occupies `coord`
/// and can be engaged in combat.
pub(crate) fn is_volkare_at(state: &GameState, coord: HexCoord) -> bool {
    is_volkare_figure_at(state, coord)
        && state
            .volkare
            .as_ref()
            .and_then(|v| v.army.as_ref())
            .is_some_and(|a| !a.is_defeated())
}

/// Return the conquered Volkare's Camp state when `coord` is on the Camp hex
/// or one of its 6 adjacent spaces (#499).
pub(crate) fn conquered_volkare_camp_at_or_adjacent(
    state: &GameState,
    coord: HexCoord,
) -> Option<&mk_types::state::VolkareCampState> {
    state
        .volkare_camp
        .as_ref()
        .filter(|camp| camp.is_conquered && coord.distance(camp.coord) <= 1)
}

/// Errors from Volkare step movement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VolkareMoveError {
    NoVolkare,
    Defeated,
    Static,
    NotOnMap,
    NotAdjacent,
}

/// Result of a successful Volkare step movement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VolkareMoveResult {
    pub from: HexCoord,
    pub to: HexCoord,
    pub on_map: bool,
}

/// Distinct mana crystal colors assigned to Indecisive Unit offer slots (#506).
pub const INDECISIVE_UNIT_COLORS: [ManaColor; 6] = [
    ManaColor::Red,
    ManaColor::Blue,
    ManaColor::Green,
    ManaColor::White,
    ManaColor::Gold,
    ManaColor::Black,
];

/// Remove a unit from `state.offers.units` while keeping `indecisive_unit_marks` index-locked.
pub(crate) fn remove_unit_offer_at(state: &mut GameState, idx: usize) -> UnitId {
    let unit_id = state.offers.units.remove(idx);
    if let Some(ref mut volkare) = state.volkare {
        if idx < volkare.indecisive_unit_marks.len() {
            volkare.indecisive_unit_marks.remove(idx);
        }
    }
    unit_id
}

/// Append a unit to `state.offers.units`, keeping mid-round additions unmarked (`None`).
pub(crate) fn push_unit_offer(state: &mut GameState, unit_id: UnitId) {
    state.offers.units.push(unit_id);
    if let Some(ref mut volkare) = state.volkare {
        if state.scenario_config.volkare_return.is_some()
            || state.scenario_config.volkare_quest.is_some()
        {
            while volkare.indecisive_unit_marks.len() + 1 < state.offers.units.len() {
                volkare.indecisive_unit_marks.push(None);
            }
            volkare.indecisive_unit_marks.push(None);
        }
    }
}

/// Assign Indecisive / Fearful Unit mana crystal marks to the first `N` offer slots.
pub(crate) fn refresh_indecisive_unit_marks(state: &mut GameState) {
    let raw_count = if let Some(ref vr) = state.scenario_config.volkare_return {
        vr.indecisive_unit_count as usize
    } else if let Some(ref vq) = state.scenario_config.volkare_quest {
        vq.fearful_unit_count as usize
    } else {
        return;
    };
    let count = raw_count.min(INDECISIVE_UNIT_COLORS.len());
    let offer_len = state.offers.units.len();
    if let Some(ref mut volkare) = state.volkare {
        volkare.indecisive_unit_marks = (0..offer_len)
            .map(|i| (i < count).then(|| INDECISIVE_UNIT_COLORS[i]))
            .collect();
    }
}

/// Spawn Volkare onto `state`, rolling his initial mana die via `state.rng`.
///
/// If Volkare already exists with an attached army, any tokens still owned by that army
/// are returned to `state.enemy_tokens` discard piles so no tokens are lost from supply.
/// When `movement_mode == VolkareMovementMode::Moving`, ensures `VOLKARE_ACTOR_ID`
/// is present in `state.turn_order` without duplicating it.
pub fn spawn_volkare(
    state: &mut GameState,
    position: Option<HexCoord>,
    movement_mode: VolkareMovementMode,
) {
    if let Some(old_army) = state.volkare.as_mut().and_then(|v| v.army.take()) {
        for token in old_army.tokens {
            state.enemy_tokens.discard_token(token.color, &token.token_id);
        }
    }
    let mana_die = ManaColor::roll(&mut state.rng);
    state.volkare = Some(VolkareState {
        position,
        movement_mode,
        mana_die,
        selected_tactic: None,
        round_order_token_flipped: false,
        is_defeated: false,
        army: None,
        deed_deck: Vec::new(),
        deed_discard: Vec::new(),
        indecisive_unit_marks: Vec::new(),
        extra_hero_skills: Vec::new(),
        slowdown_kills: 0,
        pending_turn: None,
    });
    if movement_mode == VolkareMovementMode::Moving {
        let volkare_id = PlayerId::from(VOLKARE_ACTOR_ID);
        if !state.turn_order.contains(&volkare_id) {
            state.turn_order.push(volkare_id);
        }
    }
}

/// Place or reposition Volkare's figure (e.g. on tile/camp reveal).
pub fn set_volkare_position(state: &mut GameState, position: Option<HexCoord>) {
    if let Some(ref mut volkare) = state.volkare {
        volkare.position = position;
    }
}

/// Remove Volkare from the map upon defeat.
pub fn remove_volkare_from_map(state: &mut GameState) {
    if let Some(ref mut volkare) = state.volkare {
        volkare.position = None;
        volkare.is_defeated = true;
    }
}

/// Roll Volkare's dedicated 6-sided mana die via `state.rng` and store the result.
pub fn roll_volkare_mana_die(state: &mut GameState) -> Option<ManaColor> {
    let volkare = state.volkare.as_mut()?;
    let color = ManaColor::roll(&mut state.rng);
    volkare.mana_die = color;
    Some(color)
}

/// Move Volkare 1 adjacent hex with zero cost, ignoring terrain, walls, sites, and rampaging enemies.
///
/// Does not require `target` to exist in `state.map.hexes`; reports `on_map` in the result.
pub fn execute_volkare_move(
    state: &mut GameState,
    target: HexCoord,
) -> Result<VolkareMoveResult, VolkareMoveError> {
    let volkare = state.volkare.as_ref().ok_or(VolkareMoveError::NoVolkare)?;
    if volkare.is_defeated {
        return Err(VolkareMoveError::Defeated);
    }
    if volkare.movement_mode == VolkareMovementMode::Static {
        return Err(VolkareMoveError::Static);
    }
    let from = volkare.position.ok_or(VolkareMoveError::NotOnMap)?;
    if from.distance(target) != 1 {
        return Err(VolkareMoveError::NotAdjacent);
    }
    let on_map = state.map.hexes.contains_key(&target.key());
    if let Some(ref mut v) = state.volkare {
        v.position = Some(target);
    }
    Ok(VolkareMoveResult {
        from,
        to: target,
        on_map,
    })
}

/// Scenario-parameterized composition for Volkare's persistent Deed Deck.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VolkareDeckConfig {
    pub hero: Hero,
    pub enabled_expansions: Vec<ExpansionId>,
    pub include_competitive_spells: bool,
    pub wound_count: u32,
    pub extra_cards: Vec<CardId>,
}

impl VolkareDeckConfig {
    /// Standard moving-Volkare composition: 16 hero basic actions + 4 competitive spells + `wound_count` Wounds.
    pub fn standard(
        hero: Hero,
        wound_count: u32,
        enabled_expansions: Vec<ExpansionId>,
    ) -> Self {
        Self {
            hero,
            enabled_expansions,
            include_competitive_spells: true,
            wound_count,
            extra_cards: Vec::new(),
        }
    }
}

/// Classification of a card flipped from Volkare's Deed Deck.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VolkareCardAction {
    Wound,
    Action { color: BasicManaColor },
    Spell { color: BasicManaColor },
}

/// A card popped from Volkare's Deed Deck onto his discard pile, paired with its classification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VolkareFlippedCard {
    pub card_id: CardId,
    pub action: VolkareCardAction,
}

/// Result of Volkare's shared turn prelude before scenario-specific movement/combat dispatch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VolkareTurnDirective {
    /// Wound flipped: `rolled_mana` is Volkare's freshly rolled mana die.
    Wound {
        card_id: CardId,
        rolled_mana: ManaColor,
    },
    /// Basic or Advanced Action flipped: matching Source die (if present) already rerolled.
    Action {
        card_id: CardId,
        color: BasicManaColor,
        rerolled_die_id: Option<SourceDieId>,
    },
    /// Spell flipped: matching Source die (if present) already rerolled.
    Spell {
        card_id: CardId,
        color: BasicManaColor,
        rerolled_die_id: Option<SourceDieId>,
    },
    /// Deed deck empty (Frenzy in #506): acts as Blue Spell with NO Source die reroll.
    Frenzy,
}

/// Build and shuffle Volkare's Deed Deck via `rng`.
pub fn compose_volkare_deed_deck(config: &VolkareDeckConfig, rng: &mut RngState) -> Vec<CardId> {
    let mut deck = build_starting_deck_for_expansions(config.hero, &config.enabled_expansions);
    if config.include_competitive_spells {
        deck.extend(COMPETITIVE_SPELL_IDS.iter().map(|&id| CardId::from(id)));
    }
    deck.extend(
        std::iter::repeat_with(|| CardId::from(CARD_WOUND)).take(config.wound_count as usize),
    );
    deck.extend(config.extra_cards.iter().cloned());
    rng.shuffle(&mut deck);
    deck
}

/// Populate `state.volkare`'s Deed Deck (clearing any prior discard).
///
/// Returns `false` without advancing `state.rng` when `state.volkare` is `None`.
pub fn init_volkare_deed_deck(state: &mut GameState, config: &VolkareDeckConfig) -> bool {
    let Some(ref mut volkare) = state.volkare else {
        return false;
    };
    volkare.deed_deck = compose_volkare_deed_deck(config, &mut state.rng);
    volkare.deed_discard.clear();
    true
}

/// Classify a Deed card ID for Volkare's AI prelude; returns `None` for artifacts or unknown IDs.
pub fn classify_volkare_card(card_id: &str) -> Option<VolkareCardAction> {
    let card = get_card(card_id)?;
    match card.card_type {
        DeedCardType::Wound => Some(VolkareCardAction::Wound),
        DeedCardType::BasicAction | DeedCardType::AdvancedAction => card
            .color
            .to_basic_mana_color()
            .map(|color| VolkareCardAction::Action { color }),
        DeedCardType::Spell => card
            .color
            .to_basic_mana_color()
            .map(|color| VolkareCardAction::Spell { color }),
        DeedCardType::Artifact => None,
    }
}

/// Flip the top card (index `0`) of Volkare's Deed Deck onto `deed_discard`.
///
/// Returns `None` without mutating deck state when Volkare is absent, static, defeated,
/// or has an empty deck. If a popped card cannot be classified (e.g. an artifact), it is
/// still discarded and `None` is returned so subsequent turns are not wedged.
pub fn flip_volkare_card(state: &mut GameState) -> Option<VolkareFlippedCard> {
    let volkare = state.volkare.as_mut()?;
    if volkare.movement_mode == VolkareMovementMode::Static
        || volkare.is_defeated
        || volkare.deed_deck.is_empty()
    {
        return None;
    }
    let card_id = volkare.deed_deck.remove(0);
    volkare.deed_discard.push(card_id.clone());
    let action = classify_volkare_card(card_id.as_str())?;
    Some(VolkareFlippedCard { card_id, action })
}

/// Reroll a Source die matching any color in `colors`, falling back to `Gold` during `Day`.
///
/// Considers only undepleted dice currently in the Source (`mana::is_in_source`),
/// preferring an exact match (in `colors` order) over a wild `Gold` die.
pub fn reroll_volkare_matching_source_die_for_colors(
    state: &mut GameState,
    colors: &[BasicManaColor],
) -> Option<SourceDieId> {
    let allow_gold = state.time_of_day == TimeOfDay::Day;
    let mut exact_match: Option<&SourceDieId> = None;
    let mut gold_fallback: Option<&SourceDieId> = None;

    for &color in colors {
        let target = ManaColor::from(color);
        for die in &state.source.dice {
            if !crate::mana::is_in_source(state, die) || die.is_depleted {
                continue;
            }
            if die.color == target {
                exact_match = Some(&die.id);
                break;
            }
            if allow_gold && gold_fallback.is_none() && die.color == ManaColor::Gold {
                gold_fallback = Some(&die.id);
            }
        }
        if exact_match.is_some() {
            break;
        }
    }

    let die_id = exact_match.or(gold_fallback)?.clone();
    crate::mana::reroll_die(&mut state.source, &die_id, state.time_of_day, &mut state.rng);
    Some(die_id)
}

/// Reroll a Source die matching `color`, falling back to `Gold` during `Day`.
///
/// Considers only undepleted dice currently in the Source (`mana::is_in_source`),
/// preferring an exact color match over a wild `Gold` die.
pub fn reroll_volkare_matching_source_die(
    state: &mut GameState,
    color: BasicManaColor,
) -> Option<SourceDieId> {
    reroll_volkare_matching_source_die_for_colors(state, &[color])
}

/// Execute Volkare's shared card-flip prelude (roll mana die on Wound, reroll matching Source
/// die on Action/Spell, or emit `Some(Frenzy)` without touching Source when an active moving
/// Volkare's deck is empty).
///
/// Returns `None` when Volkare is absent, static, defeated, or flips an unclassifiable card.
pub fn resolve_volkare_card_prelude(state: &mut GameState) -> Option<VolkareTurnDirective> {
    let volkare = state.volkare.as_ref()?;
    if volkare.movement_mode == VolkareMovementMode::Static || volkare.is_defeated {
        return None;
    }
    if volkare.deed_deck.is_empty() {
        return Some(VolkareTurnDirective::Frenzy);
    }
    let flipped = flip_volkare_card(state)?;
    match flipped.action {
        VolkareCardAction::Wound => {
            let rolled_mana = roll_volkare_mana_die(state)
                .expect("volkare verified present by flip_volkare_card");
            Some(VolkareTurnDirective::Wound {
                card_id: flipped.card_id,
                rolled_mana,
            })
        }
        VolkareCardAction::Action { color } => {
            let colors = mk_data::cards::action_card_colors(flipped.card_id.as_str());
            let rerolled_die_id = reroll_volkare_matching_source_die_for_colors(state, &colors);
            Some(VolkareTurnDirective::Action {
                card_id: flipped.card_id,
                color,
                rerolled_die_id,
            })
        }
        VolkareCardAction::Spell { color } => {
            let rerolled_die_id = reroll_volkare_matching_source_die(state, color);
            Some(VolkareTurnDirective::Spell {
                card_id: flipped.card_id,
                color,
                rerolled_die_id,
            })
        }
    }
}

#[derive(Debug, Clone)]
pub struct VolkareAttackOptions {
    pub target_player_idx: usize,
    pub troop_token_ids: Vec<EnemyTokenId>,
    pub can_flee: bool,
    pub flee_consequence: VolkareFleeConsequence,
    pub pre_rolled_die: Option<ManaColor>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VolkareAttackError {
    NoVolkare,
    Defeated,
    NoTroops,
    InvalidPlayer,
    CombatAlreadyActive,
    AttackAlreadyPending,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VolkareTurnOutcome {
    Completed,
    PausedForInteraction,
}

impl VolkareAttackOptions {
    /// Scenario default: all current troops, flight allowed and a fresh combat die.
    pub fn standard(
        state: &GameState,
        target_player_idx: usize,
        flee_consequence: VolkareFleeConsequence,
    ) -> Result<Self, VolkareAttackError> {
        let army = attacking_army(state)?;
        Ok(Self {
            target_player_idx,
            troop_token_ids: army.tokens.iter().map(|t| t.token_id.clone()).collect(),
            can_flee: true,
            flee_consequence,
            pre_rolled_die: None,
        })
    }
}

fn attacking_army(state: &GameState) -> Result<&VolkareArmyState, VolkareAttackError> {
    let volkare = state
        .volkare
        .as_ref()
        .ok_or(VolkareAttackError::NoVolkare)?;
    if volkare.is_defeated {
        return Err(VolkareAttackError::Defeated);
    }
    volkare
        .army
        .as_ref()
        .filter(|a| !a.is_defeated())
        .ok_or(VolkareAttackError::NoTroops)
}

/// Interrupt Volkare's turn for the scenario-selected defender. The turn slot
/// stays with Volkare until the response and any ensuing combat are complete.
pub fn initiate_volkare_attack(
    state: &mut GameState,
    options: VolkareAttackOptions,
) -> Result<(), VolkareAttackError> {
    if state.pending_volkare_attack.is_some() {
        return Err(VolkareAttackError::AttackAlreadyPending);
    }
    if state.combat.is_some() {
        return Err(VolkareAttackError::CombatAlreadyActive);
    }
    let army = attacking_army(state)?;
    // An invalid mandatory attack would leave the defender with no executable response.
    if options.troop_token_ids.is_empty()
        || options.troop_token_ids.iter().any(|id| {
            mk_data::enemies::get_enemy(&mk_data::enemy_piles::enemy_id_from_token(id)).is_none()
        })
        || crate::combat::validate_volkare_troops(army, &options.troop_token_ids).is_err()
    {
        return Err(VolkareAttackError::NoTroops);
    }
    let player = state
        .players
        .get_mut(options.target_player_idx)
        .ok_or(VolkareAttackError::InvalidPlayer)?;
    if player
        .pending
        .active
        .as_ref()
        .is_some_and(|p| !crate::legal_actions::is_turn_start_tactic_pending(p))
    {
        return Err(VolkareAttackError::InvalidPlayer);
    }
    let choice = PendingVolkareAttackChoice {
        can_flee: options.can_flee,
        token_already_flipped: player
            .flags
            .contains(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED),
    };
    player.pending.stash_turn_start_pending();
    player.pending.active = Some(ActivePending::VolkareAttack(choice));
    state.pending_volkare_attack = Some(PendingVolkareAttack {
        target_player_idx: options.target_player_idx,
        troop_token_ids: options.troop_token_ids,
        phase: VolkareAttackPhase::AwaitingResponse,
        can_flee: options.can_flee,
        flee_consequence: options.flee_consequence,
        pre_rolled_die: options.pre_rolled_die,
        combat_outcome: None,
    });
    Ok(())
}

pub(crate) fn volkare_attack_active_player(state: &GameState) -> Option<usize> {
    state
        .pending_volkare_attack
        .as_ref()
        .map(|a| a.target_player_idx)
}

/// Validate whether `player` may choose `FaceVolkareFullTurn` (requires an unflipped
/// Round Order token and at least one non-Wound card in hand, matching PvP Full Attendance).
pub(crate) fn validate_volkare_full_turn(player: &PlayerState) -> Result<(), ApplyError> {
    if player
        .flags
        .contains(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED)
    {
        return Err(ApplyError::InternalError(
            "Round Order token already flipped".into(),
        ));
    }
    if !crate::pvp::defender_can_fully_attend(player) {
        return Err(ApplyError::InternalError(
            "Full Turn requires at least one non-Wound card in hand".into(),
        ));
    }
    Ok(())
}

pub(crate) fn apply_resolve_volkare_attack(
    state: &mut GameState,
    player_idx: usize,
    decision: VolkareAttackDecision,
) -> Result<ApplyResult, ApplyError> {
    if state.pending_volkare_coop.as_ref().is_some_and(|c| {
        c.phase == mk_types::state::VolkareCoopPhase::AwaitingAttention
    }) {
        crate::volkare_coop::apply_attention_decision(state, player_idx, decision)?;
        return Ok(ApplyResult {
            needs_reenumeration: true,
            game_ended: false,
            events: Vec::new(),
        });
    }
    let attack = state
        .pending_volkare_attack
        .as_ref()
        .filter(|a| {
            a.phase == VolkareAttackPhase::AwaitingResponse && a.target_player_idx == player_idx
        })
        .ok_or_else(|| {
            ApplyError::InternalError("No Volkare attack awaiting this player".into())
        })?;
    let player = &mut state.players[player_idx];
    if decision == VolkareAttackDecision::Flee {
        if !attack.can_flee {
            return Err(ApplyError::InternalError("Cannot flee this attack".into()));
        }
        player.pending.active = None;
        if let VolkareFleeConsequence::Penalty {
            wounds_to_hand,
            reputation_delta,
            fame_delta,
        } = attack.flee_consequence
        {
            // Flight incurs a fixed scenario penalty (#489). Draw the specified number
            // from the pile without spending Mist Form's immunity to a TakeWound effect.
            crate::effect_queue::add_wounds_to_hand(player, wounds_to_hand);
            if let Some(count) = &mut state.wound_pile_count {
                *count = count.saturating_sub(wounds_to_hand);
            }
            crate::effect_queue::change_reputation(player, i32::from(reputation_delta));
            let floor = player.fame.min(0);
            player.fame = player.fame.saturating_add(fame_delta).max(floor);
        }
        return crate::action_pipeline::end_turn_result_to_apply(
            Ok(crate::end_turn::finish_volkare_turn_and_advance(state)),
            state,
        );
    }

    let full = decision == VolkareAttackDecision::FaceVolkareFullTurn;
    if full {
        validate_volkare_full_turn(player)?;
    }
    let options = crate::combat::VolkareCombatOptions {
        troop_token_ids: attack.troop_token_ids.clone(),
        pre_rolled_die: attack.pre_rolled_die,
        combat_hex_coord: player.position,
        ..Default::default()
    };
    // Entry validates troop membership before consuming RNG or changing the prompt.
    crate::combat::execute_enter_volkare_combat(state, player_idx, options)
        .map_err(|err| ApplyError::InternalError(format!("Volkare combat: {err:?}")))?;
    let player = &mut state.players[player_idx];
    player.pending.active = None;
    let attack = state
        .pending_volkare_attack
        .as_mut()
        .expect("validated attack");
    if full {
        player.flags.insert(
            PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED | PlayerFlags::TOOK_TURN_IN_ADVANCE,
        );
        attack.phase = VolkareAttackPhase::InFullTurn;
        crate::end_turn::start_player_turn(state, player_idx);
    } else {
        player
            .flags
            .insert(PlayerFlags::IS_OUT_OF_TURN_LIMITED_COMBAT);
        attack.phase = VolkareAttackPhase::InLimitedCombat;
    }
    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: Vec::new(),
    })
}

/// Scenario hook for retreats, slow-down and subsequent defenders (#506, #508).
pub(crate) fn on_volkare_attack_finished(
    state: &mut GameState,
    outcome: VolkareAttackOutcome,
) -> VolkareTurnOutcome {
    state.last_volkare_attack_outcome = Some(outcome.clone());
    if state.scenario_config.volkare_return.is_none() {
        return VolkareTurnOutcome::Completed;
    }
    let defeated_count = outcome
        .combat_outcome
        .as_ref()
        .map_or(0, |c| c.troops_defeated.len());
    finish_pending_volkare_step(state, true, defeated_count)
}

/// Scenario hook for cooperative Volkare defense completion (#506, #508).
pub(crate) fn handle_volkare_coop_finished(
    state: &mut GameState,
    outcome: VolkareCoopOutcome,
) -> VolkareTurnOutcome {
    state.last_volkare_coop_outcome = Some(outcome.clone());
    if let Some(ref vq_cfg) = state.scenario_config.volkare_quest {
        if !outcome.agreement_reached {
            let flee_wounds = match state.round {
                1..=2 => vq_cfg.retreat_wounds_by_round[0],
                3..=4 => vq_cfg.retreat_wounds_by_round[1],
                _ => vq_cfg.retreat_wounds_by_round[2],
            };
            for participant in &outcome.participants {
                if let Some(player) = state.players.get_mut(participant.player_idx) {
                    if !player.flags.contains(PlayerFlags::ELIMINATED) {
                        crate::effect_queue::add_wounds_to_hand(player, flee_wounds);
                        if let Some(count) = &mut state.wound_pile_count {
                            *count = count.saturating_sub(flee_wounds);
                        }
                    }
                }
            }
        }
        return VolkareTurnOutcome::Completed;
    }
    if state.scenario_config.volkare_return.is_none() {
        return VolkareTurnOutcome::Completed;
    }
    finish_pending_volkare_step(state, outcome.agreement_reached, outcome.troops_defeated.len())
}

fn finish_pending_volkare_step(
    state: &mut GameState,
    agreement_reached: bool,
    defeated_count: usize,
) -> VolkareTurnOutcome {
    let Some(mut pending) = state.volkare.as_mut().and_then(|v| v.pending_turn.take()) else {
        return VolkareTurnOutcome::Completed;
    };
    if state.volkare.as_ref().is_some_and(|v| v.is_defeated) {
        return VolkareTurnOutcome::Completed;
    }
    if let Some(origin) = pending.return_to_origin_after_combat.take() {
        if let Some(ref mut volkare) = state.volkare {
            volkare.position = Some(origin);
        }
    }
    let Some(vr) = state.scenario_config.volkare_return.clone() else {
        return VolkareTurnOutcome::Completed;
    };

    if pending.is_phase3_city_defense {
        pending.is_phase3_city_defense = false;
        let Some(city) = revealed_city_coord(state) else {
            return VolkareTurnOutcome::Completed;
        };
        if !agreement_reached {
            handle_undefended_city_plunder(state, city, &vr);
            if state.game_ended {
                return VolkareTurnOutcome::Completed;
            }
        } else if !vr.allow_city_plunder_and_fend_off || defeated_count < state.players.len() {
            crate::end_turn::finalize_volkare_loss(state);
            return VolkareTurnOutcome::Completed;
        } else {
            fend_off_volkare_from_city(state, city, vr.directions.blue);
            pending.came_from = None;
        }

        if pending.steps_remaining > 0 {
            if let Some(ref mut volkare) = state.volkare {
                volkare.pending_turn = Some(pending);
            }
            return advance_volkare_steps(state);
        }
        return VolkareTurnOutcome::Completed;
    }

    if pending.steps_remaining > 0 {
        if let Some(ref mut volkare) = state.volkare {
            volkare.pending_turn = Some(pending);
        }
        return advance_volkare_steps(state);
    }

    if pending.ended_on_target_hex {
        withdraw_heroes_on_volkare_hex(state, pending.came_from, pending.target_player_idx);
    }
    VolkareTurnOutcome::Completed
}

fn direction_for_color(directions: VolkareDirectionTable, color: BasicManaColor) -> HexDirection {
    match color {
        BasicManaColor::Green => directions.green,
        BasicManaColor::Blue | BasicManaColor::Red => directions.blue,
        BasicManaColor::White => directions.white,
    }
}

/// Exact integer dot product between two axial unit direction vectors on the pointy-top lattice.
/// Larger values correspond to smaller angular separation (`2` = 0°, `1` = 60°, `-1` = 120°, `-2` = 180°).
fn hex_dir_dot(a: HexDirection, b: HexDirection) -> i32 {
    let (aq, ar) = a.offset();
    let (bq, br) = b.offset();
    2 * aq * bq + aq * br + ar * bq + 2 * ar * br
}

fn revealed_city_coord(state: &GameState) -> Option<HexCoord> {
    state
        .map
        .hexes
        .values()
        .find(|h| h.site.as_ref().is_some_and(|s| s.site_type == SiteType::City))
        .map(|h| h.coord)
}

fn retreat_wounds_for_round(vr: &VolkareReturnConfig, round: u32) -> u32 {
    match round {
        1..=2 => vr.retreat_wounds_by_round[0],
        3..=4 => vr.retreat_wounds_by_round[1],
        _ => vr.retreat_wounds_by_round[2],
    }
}

fn has_remaining_tiles(state: &GameState) -> bool {
    !state.map.tile_deck.countryside.is_empty() || !state.map.tile_deck.core.is_empty()
}

fn unfilled_slot_covering(state: &GameState, coord: HexCoord) -> Option<HexCoord> {
    state
        .map
        .tile_slots
        .values()
        .find(|slot| !slot.filled && slot.coord.distance(coord) <= 1)
        .map(|slot| slot.coord)
}

fn is_valid_phase1_target(state: &GameState, coord: HexCoord) -> bool {
    state.map.hexes.contains_key(&coord.key())
        || (has_remaining_tiles(state) && unfilled_slot_covering(state, coord).is_some())
}

fn resolve_phase1_target(state: &GameState, pos: HexCoord, desired_dir: HexDirection) -> Option<HexCoord> {
    let primary = pos.neighbor(desired_dir);
    if is_valid_phase1_target(state, primary) {
        return Some(primary);
    }
    HexDirection::ALL
        .into_iter()
        .filter(|&d| is_valid_phase1_target(state, pos.neighbor(d)))
        .max_by_key(|&d| hex_dir_dot(d, desired_dir))
        .map(|d| pos.neighbor(d))
}

fn active_heroes_at_coord(state: &GameState, coord: HexCoord) -> Vec<usize> {
    state
        .players
        .iter()
        .enumerate()
        .filter(|(_, p)| !p.flags.contains(PlayerFlags::ELIMINATED) && p.position == Some(coord))
        .map(|(i, _)| i)
        .collect()
}

/// Resolve Volkare's live slot in `state.turn_order` (falling back to `current_player_index`).
pub(crate) fn volkare_turn_order_idx(state: &GameState) -> usize {
    state
        .turn_order
        .iter()
        .position(|id| is_volkare_actor(id.as_str()))
        .unwrap_or(state.current_player_index as usize)
}

fn cyclic_order_after_volkare(state: &GameState, player_idx: usize) -> usize {
    let len = state.turn_order.len().max(1);
    let pid = &state.players[player_idx].id;
    let Some(pos) = state.turn_order.iter().position(|id| id == pid) else {
        return usize::MAX;
    };
    let volkare_pos = volkare_turn_order_idx(state) % len;
    (pos + len - volkare_pos) % len
}

fn select_red_target(state: &GameState, origin: HexCoord, max_range: u32) -> Option<usize> {
    for dist in 1..=max_range {
        let mut candidates: Vec<usize> = state
            .players
            .iter()
            .enumerate()
            .filter(|(_, p)| {
                !p.flags.contains(PlayerFlags::ELIMINATED)
                    && p.position.is_some_and(|pos| origin.distance(pos) == dist)
            })
            .map(|(i, _)| i)
            .collect();
        if !candidates.is_empty() {
            candidates.sort_by_key(|&idx| {
                (
                    std::cmp::Reverse(state.players[idx].fame),
                    cyclic_order_after_volkare(state, idx),
                )
            });
            return Some(candidates[0]);
        }
    }
    None
}

fn handle_undefended_city_plunder(state: &mut GameState, city: HexCoord, vr: &VolkareReturnConfig) {
    let already_burned = state
        .map
        .hexes
        .get(&city.key())
        .and_then(|h| h.site.as_ref())
        .is_some_and(|s| s.is_burned);
    if !vr.allow_city_plunder_and_fend_off || already_burned {
        if let Some(ref mut v) = state.volkare {
            v.pending_turn = None;
        }
        crate::end_turn::finalize_volkare_loss(state);
        return;
    }
    if let Some(site) = state
        .map
        .hexes
        .get_mut(&city.key())
        .and_then(|h| h.site.as_mut())
    {
        site.is_burned = true;
    }
}

fn fend_off_volkare_from_city(state: &mut GameState, city: HexCoord, fallback_dir: HexDirection) {
    let Some(pos) = state.volkare.as_ref().and_then(|v| v.position) else {
        return;
    };
    let away_dir = HexDirection::ALL
        .into_iter()
        .find(|&d| city.neighbor(d) == pos)
        .unwrap_or(fallback_dir);
    let target = HexDirection::ALL
        .into_iter()
        .filter(|&d| pos.neighbor(d).distance(city) == 2)
        .max_by_key(|&d| (hex_dir_dot(d, away_dir), hex_dir_dot(d, fallback_dir)))
        .map(|d| pos.neighbor(d));
    if let Some(dest) = target {
        let _ = execute_volkare_move(state, dest);
    }
}

fn withdraw_heroes_on_volkare_hex(
    state: &mut GameState,
    came_from: Option<HexCoord>,
    preferred_player_idx: Option<usize>,
) {
    let Some(volkare_pos) = state.volkare.as_ref().and_then(|v| v.position) else {
        return;
    };
    let heroes: Vec<usize> = match preferred_player_idx {
        Some(idx)
            if state
                .players
                .get(idx)
                .is_some_and(|p| p.position == Some(volkare_pos)) =>
        {
            vec![idx]
        }
        _ => active_heroes_at_coord(state, volkare_pos),
    };
    for player_idx in heroes {
        let all_candidates = HexDirection::ALL.map(|d| volkare_pos.neighbor(d));
        let candidates_excl: Vec<HexCoord> = all_candidates
            .into_iter()
            .filter(|&n| Some(n) != came_from)
            .collect();
        let is_passable = |n: HexCoord| {
            state.map.hexes.get(&n.key()).is_some_and(|h| {
                !matches!(
                    h.terrain,
                    mk_types::enums::Terrain::Lake
                        | mk_types::enums::Terrain::Mountain
                        | mk_types::enums::Terrain::Ocean
                )
            })
        };
        let is_unoccupied_or_multi_hero = |n: HexCoord| {
            crate::movement::is_multi_hero_space(state, n)
                || crate::pvp::other_players_on_hex(state, player_idx, n).is_empty()
        };
        // WHY: Step down quality levels monotonically (Safe -> Passable & Unoccupied ->
        // Passable -> Any Revealed), preferring non-came_from within each level so Volkare
        // displacement avoids hero stacking and impassable terrain whenever possible.
        let safe = candidates_excl
            .iter()
            .copied()
            .find(|&n| crate::movement::is_safe_space(state, player_idx, n))
            .or_else(|| {
                all_candidates
                    .into_iter()
                    .find(|&n| crate::movement::is_safe_space(state, player_idx, n))
            })
            .or_else(|| {
                candidates_excl
                    .iter()
                    .copied()
                    .find(|&n| is_passable(n) && is_unoccupied_or_multi_hero(n))
            })
            .or_else(|| {
                all_candidates
                    .into_iter()
                    .find(|&n| is_passable(n) && is_unoccupied_or_multi_hero(n))
            })
            .or_else(|| candidates_excl.iter().copied().find(|&n| is_passable(n)))
            .or_else(|| all_candidates.into_iter().find(|&n| is_passable(n)))
            .or_else(|| {
                all_candidates
                    .into_iter()
                    .find(|&n| state.map.hexes.contains_key(&n.key()))
            });
        if let Some(dest) = safe {
            state.players[player_idx].position = Some(dest);
        }
    }
}

fn initiate_volkare_hex_encounter(
    state: &mut GameState,
    target: HexCoord,
    flee_wounds: u32,
    can_flee: bool,
    pending: &mut PendingVolkareTurn,
    is_phase3: bool,
) -> Option<VolkareTurnOutcome> {
    let defenders = active_heroes_at_coord(state, target);
    if defenders.is_empty() {
        return None;
    }
    let flee_consequence = if can_flee {
        VolkareFleeConsequence::Penalty {
            wounds_to_hand: flee_wounds,
            reputation_delta: 0,
            fame_delta: 0,
        }
    } else {
        VolkareFleeConsequence::None
    };
    if defenders.len() == 1 {
        let player_idx = defenders[0];
        let Ok(mut opts) = VolkareAttackOptions::standard(state, player_idx, flee_consequence)
        else {
            return None;
        };
        opts.can_flee = can_flee;
        if initiate_volkare_attack(state, opts).is_ok() {
            pending.is_phase3_city_defense = is_phase3;
            pending.ended_on_target_hex = !is_phase3;
            pending.target_player_idx = Some(player_idx);
            return Some(VolkareTurnOutcome::PausedForInteraction);
        }
    } else {
        let opts = crate::volkare_coop::VolkareCoopDefenseOptions {
            defender_player_idxs: defenders,
            combat_hex_coord: target,
        };
        if crate::volkare_coop::initiate_volkare_cooperative_defense(state, opts).is_ok() {
            pending.is_phase3_city_defense = is_phase3;
            pending.ended_on_target_hex = !is_phase3;
            pending.target_player_idx = None;
            return Some(VolkareTurnOutcome::PausedForInteraction);
        }
    }
    None
}

fn advance_volkare_steps(state: &mut GameState) -> VolkareTurnOutcome {
    let Some(vr) = state.scenario_config.volkare_return.clone() else {
        return VolkareTurnOutcome::Completed;
    };
    let flee_wounds = retreat_wounds_for_round(&vr, state.round);

    loop {
        let Some(mut pending) = state.volkare.as_mut().and_then(|v| v.pending_turn.take()) else {
            return VolkareTurnOutcome::Completed;
        };
        if pending.steps_remaining == 0 {
            if pending.ended_on_target_hex {
                withdraw_heroes_on_volkare_hex(state, pending.came_from, pending.target_player_idx);
            }
            return VolkareTurnOutcome::Completed;
        }
        let Some(pos) = state.volkare.as_ref().and_then(|v| v.position) else {
            return VolkareTurnOutcome::Completed;
        };
        if state.volkare.as_ref().is_some_and(|v| v.is_defeated) {
            return VolkareTurnOutcome::Completed;
        }

        pending.steps_remaining -= 1;
        let city_opt = revealed_city_coord(state);

        // Phase 3: City revealed and Volkare is adjacent to the City.
        if let Some(city) = city_opt {
            if pos.distance(city) == 1 {
                let is_conquered = state
                    .map
                    .hexes
                    .get(&city.key())
                    .and_then(|h| h.site.as_ref())
                    .is_some_and(|s| s.is_conquered);
                if !is_conquered {
                    let _ = execute_volkare_move(state, city);
                    crate::end_turn::finalize_volkare_loss(state);
                    return VolkareTurnOutcome::Completed;
                }
                let defenders = active_heroes_at_coord(state, city);
                if defenders.is_empty() {
                    handle_undefended_city_plunder(state, city, &vr);
                    if state.game_ended {
                        return VolkareTurnOutcome::Completed;
                    }
                    if pending.steps_remaining > 0 {
                        if let Some(ref mut v) = state.volkare {
                            v.pending_turn = Some(pending);
                        }
                        continue;
                    }
                    return VolkareTurnOutcome::Completed;
                }
                if let Some(paused) =
                    initiate_volkare_hex_encounter(state, city, 0, false, &mut pending, true)
                {
                    if let Some(ref mut v) = state.volkare {
                        v.pending_turn = Some(pending);
                    }
                    return paused;
                }
                return VolkareTurnOutcome::Completed;
            }

            // Phase 2: City revealed, race strictly closer (Red acts as Blue).
            let tie_color = match pending.card_action {
                VolkareTurnStepKind::Move { color } => color,
                VolkareTurnStepKind::RedAction | VolkareTurnStepKind::RedSpell => {
                    BasicManaColor::Blue
                }
            };
            let tie_dir = direction_for_color(vr.directions, tie_color);
            let cur_dist = pos.distance(city);
            let next = HexDirection::ALL
                .into_iter()
                .filter(|&d| pos.neighbor(d).distance(city) < cur_dist)
                .max_by_key(|&d| hex_dir_dot(d, tie_dir))
                .map(|d| pos.neighbor(d));
            if let Some(target) = next {
                pending.came_from = Some(pos);
                pending.ended_on_target_hex = false;
                pending.target_player_idx = None;
                let _ = execute_volkare_move(state, target);
                if let Some(paused) = initiate_volkare_hex_encounter(
                    state,
                    target,
                    flee_wounds,
                    true,
                    &mut pending,
                    false,
                ) {
                    if let Some(ref mut v) = state.volkare {
                        v.pending_turn = Some(pending);
                    }
                    return paused;
                }
            }
        } else {
            // Phase 1: City not yet revealed.
            match pending.card_action {
                VolkareTurnStepKind::RedAction | VolkareTurnStepKind::RedSpell => {
                    let is_spell = matches!(pending.card_action, VolkareTurnStepKind::RedSpell);
                    let range = if is_spell { 2 } else { 1 };
                    pending.steps_remaining = 0;
                    if let Some(player_idx) = select_red_target(state, pos, range) {
                        let flee_consequence = VolkareFleeConsequence::Penalty {
                            wounds_to_hand: flee_wounds,
                            reputation_delta: 0,
                            fame_delta: 0,
                        };
                        if let Ok(opts) =
                            VolkareAttackOptions::standard(state, player_idx, flee_consequence)
                        {
                            if initiate_volkare_attack(state, opts).is_ok() {
                                pending.ended_on_target_hex = false;
                                pending.return_to_origin_after_combat =
                                    is_spell.then_some(pos);
                                pending.target_player_idx = Some(player_idx);
                                if let Some(ref mut v) = state.volkare {
                                    v.pending_turn = Some(pending);
                                }
                                return VolkareTurnOutcome::PausedForInteraction;
                            }
                        }
                    }
                    return VolkareTurnOutcome::Completed;
                }
                VolkareTurnStepKind::Move { color } => {
                    let dir = direction_for_color(vr.directions, color);
                    if let Some(target) = resolve_phase1_target(state, pos, dir) {
                        let mut revealed_ok = true;
                        if !state.map.hexes.contains_key(&target.key()) {
                            if let Some(slot_center) = unfilled_slot_covering(state, target) {
                                revealed_ok = crate::movement::reveal_tile_at_slot(
                                    state,
                                    slot_center,
                                    None,
                                    None,
                                )
                                .is_ok();
                            }
                        }
                        if revealed_ok {
                            pending.came_from = Some(pos);
                            pending.ended_on_target_hex = false;
                            pending.target_player_idx = None;
                            let _ = execute_volkare_move(state, target);
                            if let Some(paused) = initiate_volkare_hex_encounter(
                                state,
                                target,
                                flee_wounds,
                                true,
                                &mut pending,
                                false,
                            ) {
                                if let Some(ref mut v) = state.volkare {
                                    v.pending_turn = Some(pending);
                                }
                                return paused;
                            }
                        }
                    }
                }
            }
        }

        if pending.steps_remaining > 0 {
            if let Some(ref mut v) = state.volkare {
                v.pending_turn = Some(pending);
            }
        } else {
            if pending.ended_on_target_hex {
                withdraw_heroes_on_volkare_hex(state, pending.came_from, pending.target_player_idx);
            }
            return VolkareTurnOutcome::Completed;
        }
    }
}

/// Check if `coord` lies on any tile (revealed or unrevealed) of a predefined map.
fn is_on_predefined_map(state: &GameState, coord: HexCoord) -> bool {
    state
        .map
        .tile_slots
        .values()
        .any(|slot| slot.coord.distance(coord) <= 1)
}

/// Record the outcome of a completed Volkare combat (solo assault, solo defense,
/// or finalized cooperative assault/defense).
///
/// - On army defeat: triggers `ScenarioEndTrigger::VolkareDefeated`, clears flipped-token
///   skip flags on surviving Full-Turn defenders in Volkare's Quest so they still take
///   their post-victory final turn, and sets `final_turns_remaining` (`surviving` for
///   defense, `surviving + 1` for player-initiated assault).
/// - Otherwise (Volkare's Quest): accumulates `slowdown_kills` across player attacks;
///   reaching `2 * initial_player_count` flips Volkare's Round Order token and resets
///   `slowdown_kills` to `0` (no surplus carryover).
pub(crate) fn record_volkare_combat_result(
    state: &mut GameState,
    troops_defeated_count: usize,
    volkare_army_defeated: bool,
    is_defense: bool,
    full_turn_defender_idxs: &[usize],
) {
    if volkare_army_defeated {
        if !state.scenario_end_triggered
            && state.scenario_config.end_trigger
                == mk_types::enums::ScenarioEndTrigger::VolkareDefeated
        {
            state.scenario_end_triggered = true;
            if is_defense && state.scenario_config.volkare_quest.is_some() {
                for &idx in full_turn_defender_idxs {
                    if let Some(player) = state.players.get_mut(idx) {
                        if !player.flags.contains(PlayerFlags::ELIMINATED) {
                            player.flags.remove(
                                PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED
                                    | PlayerFlags::TOOK_TURN_IN_ADVANCE,
                            );
                        }
                    }
                }
            }
            let surviving = state
                .players
                .iter()
                .filter(|p| !p.flags.contains(PlayerFlags::ELIMINATED))
                .count() as u32;
            state.final_turns_remaining = Some(if is_defense { surviving } else { surviving + 1 });
        }
        return;
    }

    if state.scenario_config.volkare_quest.is_none() || troops_defeated_count == 0 {
        return;
    }
    let threshold = 2 * state.players.len() as u32;
    if let Some(ref mut volkare) = state.volkare {
        volkare.slowdown_kills = volkare
            .slowdown_kills
            .saturating_add(troops_defeated_count as u32);
        if volkare.slowdown_kills >= threshold {
            volkare.round_order_token_flipped = true;
            volkare.slowdown_kills = 0;
        }
    }
}

/// Execute one Volkare movement step in Volkare's Quest (#508).
///
/// Never reveals unrevealed tiles. Stepping while already on the Portal wins for Volkare;
/// reaching distance `<= 3` closes the Portal and eliminates any Hero standing on it.
fn execute_volkare_quest_move_step(state: &mut GameState, card_color: BasicManaColor) {
    let (Some(vq_cfg), Some(portal_coord)) = (
        state.scenario_config.volkare_quest.clone(),
        state.volkare_quest.as_ref().map(|vq| vq.portal_coord),
    ) else {
        return;
    };
    let Some(pos) = state.volkare.as_ref().and_then(|v| v.position) else {
        return;
    };
    if pos == portal_coord {
        if let Some(ref mut vq) = state.volkare_quest {
            vq.volkare_won = true;
        }
        crate::end_turn::finalize_volkare_loss(state);
        return;
    }

    let next_coord = if pos.distance(portal_coord) == 1 {
        portal_coord
    } else {
        let dir = direction_for_color(vq_cfg.directions, card_color);
        let preferred = pos.neighbor(dir);
        if is_on_predefined_map(state, preferred) {
            preferred
        } else {
            let cur_dist = pos.distance(portal_coord);
            HexDirection::ALL
                .into_iter()
                .enumerate()
                .map(|(dir_idx, d)| (dir_idx, pos.neighbor(d)))
                .filter(|(_, n)| is_on_predefined_map(state, *n) && n.distance(portal_coord) < cur_dist)
                .min_by_key(|(dir_idx, n)| (n.distance(portal_coord), *dir_idx))
                .or_else(|| {
                    HexDirection::ALL
                        .into_iter()
                        .enumerate()
                        .map(|(dir_idx, d)| (dir_idx, pos.neighbor(d)))
                        .filter(|(_, n)| is_on_predefined_map(state, *n))
                        .min_by_key(|(dir_idx, n)| (n.distance(portal_coord), *dir_idx))
                })
                .map(|(_, n)| n)
                .unwrap_or(preferred)
        }
    };

    let _ = execute_volkare_move(state, next_coord);

    if !state.portal_closed && next_coord.distance(portal_coord) <= 3 {
        crate::end_turn::close_portal_and_eliminate_occupants(state);
        if state
            .players
            .iter()
            .all(|p| p.flags.contains(PlayerFlags::ELIMINATED))
        {
            crate::end_turn::finalize_volkare_loss(state);
        }
    }
}

/// Dispatch Volkare's flipped Deed card under Volkare's Quest (#508) rules.
fn execute_volkare_quest_turn(
    state: &mut GameState,
    directive: VolkareTurnDirective,
) -> VolkareTurnOutcome {
    let Some(vq_cfg) = state.scenario_config.volkare_quest.clone() else {
        return VolkareTurnOutcome::Completed;
    };
    let flee_wounds = match state.round {
        1..=2 => vq_cfg.retreat_wounds_by_round[0],
        3..=4 => vq_cfg.retreat_wounds_by_round[1],
        _ => vq_cfg.retreat_wounds_by_round[2],
    };

    match directive {
        VolkareTurnDirective::Wound { rolled_mana, .. } => {
            // Fearful Units: permanently remove matching marked unit slot without army growth.
            let remove_idx = state.volkare.as_ref().and_then(|v| {
                v.indecisive_unit_marks
                    .iter()
                    .position(|mark| *mark == Some(rolled_mana))
            });
            if let Some(idx) = remove_idx {
                if idx < state.offers.units.len() {
                    let _ = remove_unit_offer_at(state, idx);
                }
            }
            VolkareTurnOutcome::Completed
        }
        VolkareTurnDirective::Action {
            color: BasicManaColor::Red,
            ..
        }
        | VolkareTurnDirective::Spell {
            color: BasicManaColor::Red,
            ..
        } => {
            let max_range = if matches!(directive, VolkareTurnDirective::Spell { .. }) {
                2
            } else {
                1
            };
            let Some(pos) = state.volkare.as_ref().and_then(|v| v.position) else {
                return VolkareTurnOutcome::Completed;
            };
            let Some(target_idx) = select_red_target(state, pos, max_range) else {
                return VolkareTurnOutcome::Completed;
            };
            let Some(target_coord) = state.players[target_idx].position else {
                return VolkareTurnOutcome::Completed;
            };
            let defenders = active_heroes_at_coord(state, target_coord);
            if defenders.len() > 1 {
                let opts = crate::volkare_coop::VolkareCoopDefenseOptions {
                    defender_player_idxs: defenders,
                    combat_hex_coord: target_coord,
                };
                if crate::volkare_coop::initiate_volkare_cooperative_defense(state, opts).is_ok() {
                    return VolkareTurnOutcome::PausedForInteraction;
                }
            } else {
                let flee_consequence = VolkareFleeConsequence::Penalty {
                    wounds_to_hand: flee_wounds,
                    reputation_delta: 0,
                    fame_delta: 0,
                };
                if let Ok(opts) =
                    VolkareAttackOptions::standard(state, target_idx, flee_consequence)
                {
                    if initiate_volkare_attack(state, opts).is_ok() {
                        return VolkareTurnOutcome::PausedForInteraction;
                    }
                }
            }
            VolkareTurnOutcome::Completed
        }
        VolkareTurnDirective::Action { color, .. } => {
            execute_volkare_quest_move_step(state, color);
            VolkareTurnOutcome::Completed
        }
        VolkareTurnDirective::Spell { color, .. } => {
            for _ in 0..2 {
                if state.game_ended || state.volkare_quest.as_ref().is_some_and(|v| v.volkare_won) {
                    break;
                }
                execute_volkare_quest_move_step(state, color);
            }
            VolkareTurnOutcome::Completed
        }
        VolkareTurnDirective::Frenzy => {
            for _ in 0..2 {
                if state.game_ended || state.volkare_quest.as_ref().is_some_and(|v| v.volkare_won) {
                    break;
                }
                execute_volkare_quest_move_step(state, BasicManaColor::Blue);
            }
            VolkareTurnOutcome::Completed
        }
    }
}

/// Execute Volkare's turn in `turn_order`.
///
/// Returns immediately when absent, static, or defeated. When slowed (`round_order_token_flipped`),
/// restores the token face up and ends without flipping a Deed card; otherwise runs the Deed Deck
/// prelude and dispatches Volkare's Return / Blitz or Volkare's Quest AI.
pub fn execute_volkare_turn(state: &mut GameState) -> VolkareTurnOutcome {
    if state.pending_volkare_attack.is_some() || state.pending_volkare_coop.is_some() {
        return VolkareTurnOutcome::PausedForInteraction;
    }
    let Some(ref mut volkare) = state.volkare else {
        return VolkareTurnOutcome::Completed;
    };
    if volkare.movement_mode == VolkareMovementMode::Static || volkare.is_defeated {
        return VolkareTurnOutcome::Completed;
    }
    if volkare.round_order_token_flipped {
        volkare.round_order_token_flipped = false;
        volkare.slowdown_kills = 0;
        return VolkareTurnOutcome::Completed;
    }
    // Unspent kills from previous player attacks expire when Volkare begins an unflipped turn.
    volkare.slowdown_kills = 0;
    let Some(directive) = resolve_volkare_card_prelude(state) else {
        return VolkareTurnOutcome::Completed;
    };
    if state.scenario_config.volkare_quest.is_some() {
        return execute_volkare_quest_turn(state, directive);
    }
    if state.scenario_config.volkare_return.is_none() {
        return VolkareTurnOutcome::Completed;
    }

    match directive {
        VolkareTurnDirective::Wound { rolled_mana, .. } => {
            let remove_idx = state.volkare.as_ref().and_then(|v| {
                v.indecisive_unit_marks
                    .iter()
                    .position(|mark| *mark == Some(rolled_mana))
            });
            if let Some(idx) = remove_idx {
                let _ = remove_unit_offer_at(state, idx);
            }
            if let Some(ref mut v) = state.volkare {
                if let Some(ref mut army) = v.army {
                    crate::volkare_army::add_volkare_army_token(
                        army,
                        EnemyColor::Gray,
                        false,
                        &mut state.enemy_tokens,
                        &mut state.rng,
                    );
                }
            }
            VolkareTurnOutcome::Completed
        }
        VolkareTurnDirective::Action { color, .. } => {
            let card_action = if color == BasicManaColor::Red {
                VolkareTurnStepKind::RedAction
            } else {
                VolkareTurnStepKind::Move { color }
            };
            if let Some(ref mut v) = state.volkare {
                v.pending_turn = Some(PendingVolkareTurn {
                    card_action,
                    steps_remaining: 1,
                    came_from: None,
                    ended_on_target_hex: false,
                    return_to_origin_after_combat: None,
                    is_phase3_city_defense: false,
                    target_player_idx: None,
                });
            }
            advance_volkare_steps(state)
        }
        VolkareTurnDirective::Spell { color, .. } => {
            let city_revealed = revealed_city_coord(state).is_some();
            let (card_action, steps_remaining) = if color == BasicManaColor::Red {
                (VolkareTurnStepKind::RedSpell, if city_revealed { 2 } else { 1 })
            } else {
                (VolkareTurnStepKind::Move { color }, 2)
            };
            if let Some(ref mut v) = state.volkare {
                v.pending_turn = Some(PendingVolkareTurn {
                    card_action,
                    steps_remaining,
                    came_from: None,
                    ended_on_target_hex: false,
                    return_to_origin_after_combat: None,
                    is_phase3_city_defense: false,
                    target_player_idx: None,
                });
            }
            advance_volkare_steps(state)
        }
        VolkareTurnDirective::Frenzy => {
            if let Some(ref mut v) = state.volkare {
                v.pending_turn = Some(PendingVolkareTurn {
                    card_action: VolkareTurnStepKind::Move {
                        color: BasicManaColor::Blue,
                    },
                    steps_remaining: 2,
                    came_from: None,
                    ended_on_target_hex: false,
                    return_to_origin_after_combat: None,
                    is_phase3_city_defense: false,
                    target_player_idx: None,
                });
            }
            advance_volkare_steps(state)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use arrayvec::ArrayVec;
    use mk_data::cards::{
        CARD_BANNER_OF_COMMAND, CARD_BLOOD_RAGE, CARD_DETERMINATION, CARD_FIREBALL,
        CARD_IMPROVISATION, CARD_MANA_CLAIM, CARD_MARCH, CARD_RAGE, CARD_TOVAK_COLD_TOUGHNESS,
        CARD_TOVAK_INSTINCT,
    };
    use mk_data::enemies::ENEMY_PROWLERS;
    use mk_data::enemy_piles::format_enemy_token_id;
    use mk_data::skills::SKILL_NOROWAS_PRAYER_OF_WEATHER;
    use mk_data::tactics::{TACTIC_EARLY_BIRD, TACTIC_GREAT_START, TACTIC_THE_RIGHT_MOMENT};
    use mk_types::enums::{
        BasicManaColor, EnemyColor, Hero, RampagingEnemyType, RoundPhase, SiteType, TacticRemovalMode,
        Terrain, TileId, TimeOfDay,
    };
    use mk_types::hex::HexEdge;
    use mk_types::ids::{CardId, EnemyTokenId, ModifierId, SkillId, TacticId};
    use mk_types::legal_action::LegalAction;
    use mk_types::modifier::{
        ActiveModifier, ModifierDuration, ModifierEffect, ModifierScope, ModifierSource,
        TerrainOrAll,
    };
    use mk_types::state::{HexEnemy, HexState, Site, SourceDie, StoredManaDie};

    use crate::action_pipeline::apply_legal_action;
    use crate::legal_actions::enumerate_legal_actions;
    use crate::movement::{evaluate_move_step, execute_move, find_provoked_rampaging_enemies};
    use crate::setup::{create_solo_game, create_two_player_game};
    use crate::undo::UndoStack;

    const DIE_0: &str = "die_0";
    const DIE_1: &str = "die_1";
    const DIE_2: &str = "die_2";
    const DIE_3: &str = "die_3";
    const DIE_4: &str = "die_4";
    const DIE_5: &str = "die_5";
    const DIE_6: &str = "die_6";
    const MOD_MANA_CLAIM: &str = "mod_mana_claim";
    const MOD_MANA_CURSE: &str = "mod_mana_curse";
    const UNKNOWN_CARD_ID: &str = "unknown_volkare_card";

    fn make_source_die(id: &str, color: ManaColor, is_depleted: bool) -> SourceDie {
        SourceDie {
            id: SourceDieId::from(id),
            color,
            is_depleted,
            taken_by_player_id: None,
        }
    }

    fn insert_hex(state: &mut GameState, coord: HexCoord, terrain: Terrain, site: Option<Site>) {
        state.map.hexes.insert(
            coord.key(),
            HexState {
                coord,
                terrain,
                tile_id: TileId::StartingA,
                site,
                rampaging_enemies: ArrayVec::new(),
                enemies: ArrayVec::new(),
                ruins_token: None,
                shield_tokens: Vec::new(),
            },
        );
    }

    fn setup_solo_volkare_game(seed: u32, mode: VolkareMovementMode) -> GameState {
        let mut state = create_solo_game(seed, Hero::Norowas);
        state.dummy_player = None;
        state.dummy_player_tactic = None;
        state.turn_order = vec![state.players[0].id.clone()];
        spawn_volkare(&mut state, Some(HexCoord::new(0, 0)), mode);
        state
    }

    #[test]
    fn volkare_attack_rejects_unknown_troops_before_a_mandatory_fight() {
        const UNKNOWN_ENEMY: &str = "unknown_volkare_troop";
        let mut state = setup_solo_volkare_game(51, VolkareMovementMode::Moving);
        state.volkare.as_mut().unwrap().army = Some(VolkareArmyState {
            level: 4,
            tokens: vec![HexEnemy {
                token_id: EnemyTokenId::from(format_enemy_token_id(UNKNOWN_ENEMY, 1)),
                color: EnemyColor::Green,
                is_revealed: false,
            }],
        });
        let mut options =
            VolkareAttackOptions::standard(&state, 0, VolkareFleeConsequence::None).unwrap();
        options.can_flee = false;
        assert_eq!(
            initiate_volkare_attack(&mut state, options),
            Err(VolkareAttackError::NoTroops)
        );
        assert!(state.pending_volkare_attack.is_none());
        assert!(state.players[0].pending.active.is_none());
    }

    #[test]
    fn volkare_attack_rejects_invalid_interruptions_without_overwriting_a_choice() {
        use VolkareAttackError::*;
        let mut state = create_solo_game(43, Hero::Norowas);
        let standard = |state: &GameState| {
            VolkareAttackOptions::standard(state, 0, VolkareFleeConsequence::None)
        };
        assert_eq!(standard(&state).unwrap_err(), NoVolkare);
        spawn_volkare(&mut state, None, VolkareMovementMode::Moving);
        assert_eq!(standard(&state).unwrap_err(), NoTroops);
        let army = crate::volkare_army::create_volkare_army(
            4,
            false,
            &mut state.enemy_tokens,
            &mut state.rng,
        );
        state.volkare.as_mut().unwrap().army = Some(army);
        let options = standard(&state).unwrap();
        let mut bad = options.clone();
        bad.troop_token_ids.clear();
        assert_eq!(initiate_volkare_attack(&mut state, bad), Err(NoTroops));
        let mut duplicate = options.clone();
        duplicate
            .troop_token_ids
            .push(options.troop_token_ids[0].clone());
        assert_eq!(
            initiate_volkare_attack(&mut state, duplicate),
            Err(NoTroops)
        );
        let invalid = VolkareAttackOptions {
            target_player_idx: 1,
            ..options.clone()
        };
        assert_eq!(
            initiate_volkare_attack(&mut state, invalid),
            Err(InvalidPlayer)
        );
        state.combat = Some(Box::default());
        assert_eq!(
            initiate_volkare_attack(&mut state, options.clone()),
            Err(CombatAlreadyActive)
        );
        state.combat = None;
        state.players[0].pending.active = Some(ActivePending::PlunderDecision);
        assert_eq!(
            initiate_volkare_attack(&mut state, options.clone()),
            Err(InvalidPlayer)
        );
        assert!(matches!(
            state.players[0].pending.active,
            Some(ActivePending::PlunderDecision)
        ));
        assert!(state.pending_volkare_attack.is_none());
        remove_volkare_from_map(&mut state);
        assert_eq!(initiate_volkare_attack(&mut state, options), Err(Defeated));
    }

    #[test]
    fn volkare_attack_resumes_at_the_prompt_without_replaying_the_deed() {
        let mut state = setup_solo_volkare_game(41, VolkareMovementMode::Moving);
        state.round_phase = RoundPhase::PlayerTurns;
        let army = crate::volkare_army::create_volkare_army(
            4,
            false,
            &mut state.enemy_tokens,
            &mut state.rng,
        );
        let general = state.volkare.as_mut().unwrap();
        general.army = Some(army);
        general.deed_deck.push(CardId::from(CARD_WOUND));
        let mut options =
            VolkareAttackOptions::standard(&state, 0, VolkareFleeConsequence::None).unwrap();
        options.can_flee = false;
        options.troop_token_ids.truncate(1);
        initiate_volkare_attack(&mut state, options.clone()).unwrap();
        assert_eq!(
            initiate_volkare_attack(&mut state, options),
            Err(VolkareAttackError::AttackAlreadyPending)
        );
        let mut restored: GameState =
            serde_json::from_slice(&serde_json::to_vec(&state).unwrap()).unwrap();
        assert!(matches!(
            crate::end_turn::advance_turn_pub(&mut restored, 0),
            crate::end_turn::EndTurnResult::VolkareInteraction
        ));
        assert_eq!(restored.current_player_index, 1);
        assert_eq!(restored.volkare.as_ref().unwrap().deed_deck.len(), 1);
        let rng = restored.rng;
        assert!(
            apply_resolve_volkare_attack(&mut restored, 0, VolkareAttackDecision::Flee).is_err()
        );
        assert!(apply_resolve_volkare_attack(
            &mut restored,
            1,
            VolkareAttackDecision::FaceVolkareLimited
        )
        .is_err());
        assert_eq!(restored.rng, rng);
        apply_resolve_volkare_attack(&mut restored, 0, VolkareAttackDecision::FaceVolkareLimited)
            .unwrap();
        assert_eq!(restored.combat.as_ref().unwrap().enemies.len(), 2);
        assert!(apply_resolve_volkare_attack(
            &mut restored,
            0,
            VolkareAttackDecision::FaceVolkareFullTurn
        )
        .is_err());
    }

    fn play_first_card_and_end_turn(
        state: &mut GameState,
        undo: &mut UndoStack,
        player_idx: usize,
    ) {
        let card_id = state.players[player_idx].hand[0].clone();
        let epoch = state.action_epoch;
        apply_legal_action(
            state,
            undo,
            player_idx,
            &LegalAction::PlayCardBasic {
                hand_index: 0,
                card_id,
            },
            epoch,
        )
        .unwrap();
        let epoch = state.action_epoch;
        apply_legal_action(state, undo, player_idx, &LegalAction::EndTurn, epoch).unwrap();
    }

    #[test]
    fn volkare_moves_across_all_terrains_ignoring_cost() {
        let mut state = setup_solo_volkare_game(7, VolkareMovementMode::Moving);
        state.scenario_config.cities_can_be_entered = false;

        let lake = HexCoord::new(1, 0);
        let mountain = HexCoord::new(1, -1);
        let forest = HexCoord::new(0, -1);
        let city = HexCoord::new(-1, 0);
        let off_map = HexCoord::new(-2, 0);

        insert_hex(&mut state, lake, Terrain::Lake, None);
        insert_hex(&mut state, mountain, Terrain::Mountain, None);
        insert_hex(&mut state, forest, Terrain::Forest, None);
        insert_hex(
            &mut state,
            city,
            Terrain::Plains,
            Some(Site {
                site_type: SiteType::City,
                owner: None,
                is_conquered: false,
                is_burned: false,
                is_secret: false,
                city_color: Some(BasicManaColor::Blue),
                mine_color: None,
                deep_mine_colors: None,
            }),
        );
        state.map.hexes.remove(&off_map.key());

        let r1 = execute_volkare_move(&mut state, lake).unwrap();
        assert_eq!(r1, VolkareMoveResult { from: HexCoord::new(0, 0), to: lake, on_map: true });

        let r2 = execute_volkare_move(&mut state, mountain).unwrap();
        assert_eq!(r2, VolkareMoveResult { from: lake, to: mountain, on_map: true });

        let r3 = execute_volkare_move(&mut state, forest).unwrap();
        assert_eq!(r3, VolkareMoveResult { from: mountain, to: forest, on_map: true });

        let r4 = execute_volkare_move(&mut state, city).unwrap();
        assert_eq!(r4, VolkareMoveResult { from: forest, to: city, on_map: true });

        let r5 = execute_volkare_move(&mut state, off_map).unwrap();
        assert_eq!(r5, VolkareMoveResult { from: city, to: off_map, on_map: false });
        assert_eq!(state.volkare.as_ref().unwrap().position, Some(off_map));
    }

    #[test]
    fn volkare_ignores_walls_while_player_pays_wall_cost() {
        let mut state = setup_solo_volkare_game(11, VolkareMovementMode::Moving);
        state.round_phase = RoundPhase::PlayerTurns;
        state.players[0].selected_tactic = Some(TacticId::from(TACTIC_EARLY_BIRD));

        let from = HexCoord::new(0, 0);
        let to = HexCoord::new(1, 0);
        let ramp_hex = HexCoord::new(1, -1); // adjacent to both `from` and `to`

        insert_hex(&mut state, from, Terrain::Plains, None);
        insert_hex(&mut state, to, Terrain::Forest, None);
        insert_hex(&mut state, ramp_hex, Terrain::Plains, None);

        {
            let h = state.map.hexes.get_mut(&ramp_hex.key()).unwrap();
            h.rampaging_enemies.push(RampagingEnemyType::OrcMarauder);
            h.enemies.push(HexEnemy {
                token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1)),
                color: EnemyColor::Green,
                is_revealed: true,
            });
        }

        // Walls between from->to and between to->ramp_hex.
        state.map.walls.insert(HexEdge::new(from, to));
        state.map.walls.insert(HexEdge::new(to, ramp_hex));

        // Apply -2 terrain cost discount (min 1): Forest (3) -> 1, then +1 wall => 2.
        state.active_modifiers.push(ActiveModifier {
            id: mk_types::ids::ModifierId::from("weather_discount"),
            source: ModifierSource::Skill {
                skill_id: SkillId::from(SKILL_NOROWAS_PRAYER_OF_WEATHER),
                player_id: state.players[0].id.clone(),
            },
            duration: ModifierDuration::Turn,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::TerrainCost {
                terrain: TerrainOrAll::All,
                amount: -2,
                minimum: 1,
                replace_cost: None,
                coordinate: None,
            },
            created_at_round: 1,
            created_by_player_id: state.players[0].id.clone(),
        });

        // Player evaluation and move across the wall pays +1 (unaffected by discount) and does not provoke across wall.
        assert_eq!(evaluate_move_step(&state, 0, from, to).cost, Some(2));
        assert!(
            find_provoked_rampaging_enemies(&state, 0, from, to).is_empty(),
            "Rampaging enemy separated from `to` by a wall must not provoke"
        );
        state.players[0].position = Some(from);
        state.players[0].move_points = 2;
        let move_res = execute_move(&mut state, 0, to).unwrap();
        assert_eq!(move_res.cost, 2);
        assert!(move_res.provocation.is_none());
        assert_eq!(state.players[0].move_points, 0);
        assert!(state.combat.is_none());

        // Volkare crosses the exact same wall with zero cost and zero block.
        set_volkare_position(&mut state, Some(from));
        let v_res = execute_volkare_move(&mut state, to).unwrap();
        assert_eq!(v_res, VolkareMoveResult { from, to, on_map: true });
        assert_eq!(state.volkare.as_ref().unwrap().position, Some(to));
    }

    #[test]
    fn volkare_does_not_provoke_rampaging_or_interact_with_sites() {
        let mut state = setup_solo_volkare_game(19, VolkareMovementMode::Moving);
        let start = HexCoord::new(0, 0);
        let adj_step = HexCoord::new(1, 0);
        let ramp_hex = HexCoord::new(1, -1); // common neighbor of start and adj_step
        let keep_hex = HexCoord::new(2, -1);

        insert_hex(&mut state, start, Terrain::Plains, None);
        insert_hex(&mut state, adj_step, Terrain::Plains, None);
        insert_hex(&mut state, ramp_hex, Terrain::Plains, None);
        {
            let h = state.map.hexes.get_mut(&ramp_hex.key()).unwrap();
            h.rampaging_enemies.push(RampagingEnemyType::OrcMarauder);
            h.enemies.push(HexEnemy {
                token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1)),
                color: EnemyColor::Green,
                is_revealed: false,
            });
        }
        insert_hex(
            &mut state,
            keep_hex,
            Terrain::Hills,
            Some(Site {
                site_type: SiteType::Keep,
                owner: None,
                is_conquered: false,
                is_burned: false,
                is_secret: false,
                city_color: None,
                mine_color: None,
                deep_mine_colors: None,
            }),
        );
        state
            .map
            .hexes
            .get_mut(&keep_hex.key())
            .unwrap()
            .enemies
            .push(HexEnemy {
                token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 2)),
                color: EnemyColor::Gray,
                is_revealed: false,
            });

        let rep_before = state.players[0].reputation;
        set_volkare_position(&mut state, Some(start));

        // Step past rampaging hex, directly onto rampaging hex, and onto unconquered fortified Keep.
        execute_volkare_move(&mut state, adj_step).unwrap();
        execute_volkare_move(&mut state, ramp_hex).unwrap();
        execute_volkare_move(&mut state, keep_hex).unwrap();

        assert!(state.combat.is_none());
        assert_eq!(state.players[0].reputation, rep_before);
        assert!(
            state.map.hexes[&ramp_hex.key()].enemies.iter().all(|e| !e.is_revealed),
            "Rampaging enemy token must remain unrevealed"
        );
        let keep = state.map.hexes.get(&keep_hex.key()).unwrap();
        assert!(!keep.site.as_ref().unwrap().is_conquered);
        assert!(
            keep.enemies.iter().all(|e| !e.is_revealed),
            "Keep garrison must remain unrevealed"
        );
    }

    #[test]
    fn static_volkare_cannot_move_and_does_not_take_turns() {
        let mut state = create_solo_game(33, Hero::Arythea);
        spawn_volkare(&mut state, Some(HexCoord::new(0, 0)), VolkareMovementMode::Static);

        // Static Volkare is omitted from turn_order and coexists with DummyPlayer.
        assert!(!state.turn_order.iter().any(|id| is_volkare_actor(id.as_str())));
        assert!(state.dummy_player.is_some());
        assert_eq!(
            execute_volkare_move(&mut state, HexCoord::new(1, 0)),
            Err(VolkareMoveError::Static)
        );
        state.volkare.as_mut().unwrap().round_order_token_flipped = true;
        execute_volkare_turn(&mut state);
        assert!(
            state.volkare.as_ref().unwrap().round_order_token_flipped,
            "Static Volkare must not execute or clear round_order_token_flipped"
        );

        // DummyPlayer turn still executes normally in turn_order alongside static Volkare.
        let dummy_idx_before = state.dummy_player.as_ref().unwrap().current_turn_index;
        let mut next_turn_idx = 1; // points to __dummy__
        crate::end_turn::advance_past_non_player_turns(&mut state, &mut next_turn_idx, None);
        assert_eq!(next_turn_idx, 0);
        assert_eq!(
            state.dummy_player.as_ref().unwrap().current_turn_index,
            dummy_idx_before + 1
        );

        // Also cover lifecycle error variants on a moving Volkare.
        spawn_volkare(&mut state, None, VolkareMovementMode::Moving);
        assert_eq!(
            execute_volkare_move(&mut state, HexCoord::new(1, 0)),
            Err(VolkareMoveError::NotOnMap)
        );
        set_volkare_position(&mut state, Some(HexCoord::new(0, 0)));
        assert_eq!(
            execute_volkare_move(&mut state, HexCoord::new(2, 0)),
            Err(VolkareMoveError::NotAdjacent)
        );
        remove_volkare_from_map(&mut state);
        assert_eq!(
            execute_volkare_move(&mut state, HexCoord::new(1, 0)),
            Err(VolkareMoveError::Defeated)
        );
        state.volkare = None;
        assert_eq!(
            execute_volkare_move(&mut state, HexCoord::new(1, 0)),
            Err(VolkareMoveError::NoVolkare)
        );
    }

    #[test]
    fn volkare_mana_die_rolls_deterministically_with_rng() {
        let mut state_a = create_solo_game(101, Hero::Tovak);
        let mut state_b = create_solo_game(101, Hero::Tovak);

        // When no Volkare is present, roll_volkare_mana_die returns None without advancing RNG.
        let rng_before = state_a.rng;
        assert_eq!(roll_volkare_mana_die(&mut state_a), None);
        assert_eq!(state_a.rng, rng_before);

        spawn_volkare(&mut state_a, None, VolkareMovementMode::Moving);
        spawn_volkare(&mut state_b, None, VolkareMovementMode::Moving);
        assert_eq!(
            state_a.volkare.as_ref().unwrap().mana_die,
            state_b.volkare.as_ref().unwrap().mana_die
        );
        assert_eq!(state_a.rng, state_b.rng);

        for _ in 0..10 {
            let rng_prev = state_a.rng;
            let c_a = roll_volkare_mana_die(&mut state_a).unwrap();
            let c_b = roll_volkare_mana_die(&mut state_b).unwrap();
            assert_eq!(c_a, c_b);
            assert_eq!(state_a.volkare.as_ref().unwrap().mana_die, c_a);
            assert_ne!(state_a.rng, rng_prev);
        }
    }

    #[test]
    fn volkare_participates_in_tactic_selection_and_round_order_integration() {
        let mut state = setup_solo_volkare_game(42, VolkareMovementMode::Moving);
        state.scenario_config.tactic_removal_mode = TacticRemovalMode::AllUsed;
        state.available_tactics = vec![
            TacticId::from(TACTIC_EARLY_BIRD),
            TacticId::from(TACTIC_THE_RIGHT_MOMENT),
        ];
        let mut undo = UndoStack::new();

        assert!(
            !state
                .tactics_selection_order
                .iter()
                .any(|id| is_volkare_actor(id.as_str())),
            "VOLKARE_ACTOR_ID must never enter tactics_selection_order"
        );

        // Human picks TheRightMoment (#6); Volkare deterministically gets EarlyBird (#1).
        let epoch = state.action_epoch;
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::SelectTactic {
                tactic_id: TacticId::from(TACTIC_THE_RIGHT_MOMENT),
            },
            epoch,
        )
        .unwrap();

        assert_eq!(state.round_phase, RoundPhase::PlayerTurns);
        assert_eq!(
            state.volkare.as_ref().unwrap().selected_tactic,
            Some(TacticId::from(TACTIC_EARLY_BIRD))
        );
        assert_eq!(
            state.turn_order,
            vec![PlayerId::from(VOLKARE_ACTOR_ID), state.players[0].id.clone()]
        );
        // Volkare acted first automatically, so human is now active.
        assert_eq!(state.current_player_index, 1);

        // Flip Volkare's round-order token (slow-down) and end human's turn to cycle back through Volkare.
        state.volkare.as_mut().unwrap().round_order_token_flipped = true;
        // Keep cards in hand so round doesn't auto-end when playing 1 card.
        state.players[0].hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_MARCH)];
        play_first_card_and_end_turn(&mut state, &mut undo, 0);
        assert!(
            !state.volkare.as_ref().unwrap().round_order_token_flipped,
            "Volkare's next turn must clear round_order_token_flipped and skip action"
        );
        assert_eq!(state.current_player_index, 1);

        // Set round 2 (Night) before calling end_round so end_round transitions to Round 3 (Day)
        // and we can directly verify EarlyBird was NOT removed while human's TheRightMoment WAS removed.
        state.round = 2;
        state.time_of_day = TimeOfDay::Night;
        crate::end_turn::end_round(&mut state);
        assert_eq!(state.round_phase, RoundPhase::TacticsSelection);
        assert_eq!(state.volkare.as_ref().unwrap().selected_tactic, None);
        assert!(
            state
                .available_tactics
                .contains(&TacticId::from(TACTIC_EARLY_BIRD)),
            "Volkare's tactic must NOT be added to removed_tactics"
        );
        assert!(
            !state
                .available_tactics
                .contains(&TacticId::from(TACTIC_THE_RIGHT_MOMENT)),
            "Human's tactic must be removed under TacticRemovalMode::AllUsed"
        );
        assert!(
            !state
                .tactics_selection_order
                .iter()
                .any(|id| is_volkare_actor(id.as_str())),
            "end_round must exclude VOLKARE_ACTOR_ID from tactics_selection_order"
        );
    }

    #[test]
    fn multiplayer_end_of_round_skip_skips_volkare_turn() {
        let mut state = create_two_player_game(55, Hero::Arythea, Hero::Tovak);
        spawn_volkare(&mut state, Some(HexCoord::new(0, 0)), VolkareMovementMode::Moving);
        state.round_phase = RoundPhase::PlayerTurns;
        state.turn_order = vec![
            state.players[0].id.clone(),
            PlayerId::from(VOLKARE_ACTOR_ID),
            state.players[1].id.clone(),
        ];
        state.current_player_index = 0;
        // Mark Volkare's flipped token to prove `execute_volkare_turn` is NOT called during EoR skip.
        state.volkare.as_mut().unwrap().round_order_token_flipped = true;

        // Player 0 announces End of Round at turn start (empty deck) -> immediately forfeits and skips Volkare.
        state.players[0].deck.clear();
        state.players[0].hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_MARCH)];
        state.players[1].hand = vec![CardId::from(CARD_MARCH)];
        let mut undo = UndoStack::new();
        let epoch = state.action_epoch;
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::AnnounceEndOfRound,
            epoch,
        )
        .unwrap();

        assert_eq!(
            state.end_of_round_announced_by,
            Some(state.players[0].id.clone())
        );
        assert_eq!(
            state.current_player_index, 2,
            "Turn must advance past Volkare directly to player_1"
        );
        assert!(
            state.volkare.as_ref().unwrap().round_order_token_flipped,
            "Volkare turn execution must be skipped when end_of_round_announced_by is set"
        );
    }

    #[test]
    fn end_round_resets_volkare_flipped_token_and_tactic() {
        let mut state = create_two_player_game(59, Hero::Arythea, Hero::Tovak);
        spawn_volkare(&mut state, Some(HexCoord::new(0, 0)), VolkareMovementMode::Moving);
        state.round_phase = RoundPhase::PlayerTurns;
        state.turn_order = vec![
            state.players[0].id.clone(),
            PlayerId::from(VOLKARE_ACTOR_ID),
            state.players[1].id.clone(),
        ];
        state.current_player_index = 0;
        {
            let v = state.volkare.as_mut().unwrap();
            v.selected_tactic = Some(TacticId::from(TACTIC_EARLY_BIRD));
            v.round_order_token_flipped = true;
        }

        state.players[0].deck.clear();
        state.players[0].hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_MARCH)];
        state.players[1].hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_MARCH)];
        let mut undo = UndoStack::new();

        // Player 0 announces End of Round at turn start -> immediately forfeits and skips Volkare (flipped stays true).
        let epoch = state.action_epoch;
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::AnnounceEndOfRound,
            epoch,
        )
        .unwrap();
        assert!(state.volkare.as_ref().unwrap().round_order_token_flipped);
        assert_eq!(state.current_player_index, 2);

        // Player 1 completes their final turn -> triggers end_round -> resets Volkare state.
        play_first_card_and_end_turn(&mut state, &mut undo, 1);
        assert_eq!(state.round, 2);
        assert_eq!(state.round_phase, RoundPhase::TacticsSelection);
        let v = state.volkare.as_ref().unwrap();
        assert!(!v.round_order_token_flipped);
        assert_eq!(v.selected_tactic, None);
    }

    #[test]
    fn scenario_end_triggered_skips_volkare_turn() {
        let mut state = create_two_player_game(57, Hero::Arythea, Hero::Tovak);
        spawn_volkare(&mut state, Some(HexCoord::new(0, 0)), VolkareMovementMode::Moving);
        state.round_phase = RoundPhase::PlayerTurns;
        state.turn_order = vec![
            state.players[0].id.clone(),
            PlayerId::from(VOLKARE_ACTOR_ID),
            state.players[1].id.clone(),
        ];
        state.current_player_index = 0;
        state.scenario_end_triggered = true;
        state.final_turns_remaining = Some(2);
        state.end_of_round_announced_by = None;
        state.volkare.as_mut().unwrap().round_order_token_flipped = true;

        state.players[0].hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_MARCH)];
        state.players[1].hand = vec![CardId::from(CARD_MARCH)];
        let mut undo = UndoStack::new();
        play_first_card_and_end_turn(&mut state, &mut undo, 0);

        assert!(state.end_of_round_announced_by.is_none());
        assert_eq!(
            state.current_player_index, 2,
            "Turn must advance past Volkare directly to player_1"
        );
        assert!(
            state.volkare.as_ref().unwrap().round_order_token_flipped,
            "Volkare turn execution must be skipped when scenario_end_triggered is true"
        );
    }

    #[test]
    fn volkare_first_in_round_1_turn_order_after_slow_human_tactic() {
        let mut state = setup_solo_volkare_game(66, VolkareMovementMode::Moving);
        state.available_tactics = vec![
            TacticId::from(TACTIC_EARLY_BIRD),
            TacticId::from(TACTIC_GREAT_START),
        ];
        state.players[0].hand.clear();
        state.players[0].deck = vec![CardId::from(CARD_MARCH), CardId::from(CARD_MARCH)];
        // Great Start (#2) vs Early Bird (#1): Volkare is #1 and goes first in turn_order.
        // Mark flipped token to verify `execute_volkare_turn` actually ran on turn 1.
        state.volkare.as_mut().unwrap().round_order_token_flipped = true;

        let mut undo = UndoStack::new();
        let epoch = state.action_epoch;
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::SelectTactic {
                tactic_id: TacticId::from(TACTIC_GREAT_START),
            },
            epoch,
        )
        .unwrap();

        assert_eq!(state.round_phase, RoundPhase::PlayerTurns);
        assert_eq!(
            state.turn_order[0],
            PlayerId::from(VOLKARE_ACTOR_ID),
            "Volkare (#1) should sort ahead of Great Start (#2)"
        );
        assert_eq!(
            state.players[0].hand.len(),
            2,
            "Final selector's on-pick effects (Great Start draw 2) must be applied"
        );
        assert!(
            !state.volkare.as_ref().unwrap().round_order_token_flipped,
            "Volkare's turn 1 must execute automatically via advance_past_non_player_turns"
        );
        assert_eq!(
            state.current_player_index, 1,
            "current_player_index must advance past Volkare to human player"
        );
        let legal = enumerate_legal_actions(&state, 0);
        assert!(
            !legal.actions.is_empty(),
            "Human player must have legal actions after Volkare's turn 1"
        );
    }

    #[test]
    fn solo_interactive_skill_window_without_dummy_player() {
        let mut state = setup_solo_volkare_game(77, VolkareMovementMode::Moving);
        assert!(state.dummy_player.is_none());
        assert_eq!(state.players.len(), 1);
        state.round_phase = RoundPhase::PlayerTurns;
        state.players[0].selected_tactic = Some(TacticId::from(TACTIC_EARLY_BIRD));
        state.players[0]
            .skills
            .push(SkillId::from(SKILL_NOROWAS_PRAYER_OF_WEATHER));
        state.players[0].hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_MARCH)];
        state.players[0].deck = vec![CardId::from(CARD_MARCH), CardId::from(CARD_MARCH)];
        state.turn_number = 0;

        let mut undo = UndoStack::new();
        let epoch = state.action_epoch;
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::UseSkill {
                skill_id: SkillId::from(SKILL_NOROWAS_PRAYER_OF_WEATHER),
            },
            epoch,
        )
        .unwrap();
        assert_eq!(state.interactive_skill_center.len(), 1);

        // End turn 0 -> turn 1: solo return window opens for the owner.
        play_first_card_and_end_turn(&mut state, &mut undo, 0);
        assert_eq!(state.turn_number, 1);
        assert_eq!(
            state.interactive_skill_center.len(),
            1,
            "Center skill must NOT be expired immediately as in multiplayer"
        );
        let legal = enumerate_legal_actions(&state, 0);
        assert!(
            legal.actions.contains(&LegalAction::ReturnInteractiveSkill {
                skill_id: SkillId::from(SKILL_NOROWAS_PRAYER_OF_WEATHER),
            }),
            "Solo player must be able to return their own interactive skill on turn + 1"
        );

        // End turn 1 -> turn 2 without returning: solo window expires.
        play_first_card_and_end_turn(&mut state, &mut undo, 0);
        assert_eq!(state.turn_number, 2);
        assert!(
            state.interactive_skill_center.is_empty(),
            "Solo center skill must expire once turn > placement_turn + 1"
        );
    }

    #[test]
    fn client_state_projects_volkare_and_walls() {
        let mut state = setup_solo_volkare_game(88, VolkareMovementMode::Moving);
        {
            let v = state.volkare.as_mut().unwrap();
            v.selected_tactic = Some(TacticId::from(TACTIC_EARLY_BIRD));
            v.round_order_token_flipped = true;
        }
        let edge = HexEdge::new(HexCoord::new(0, 0), HexCoord::new(1, 0));
        state.map.walls.insert(edge);
        let client = crate::client_state::to_client_state(&state, &state.players[0].id);

        assert_eq!(client.map.walls, vec![edge]);
        let v = client.volkare.expect("client volkare should be projected");
        let true_v = state.volkare.as_ref().unwrap();
        assert_eq!(v.position, true_v.position);
        assert_eq!(v.movement_mode, true_v.movement_mode);
        assert_eq!(v.mana_die, true_v.mana_die);
        assert_eq!(v.selected_tactic, Some(TacticId::from(TACTIC_EARLY_BIRD)));
        assert!(v.round_order_token_flipped);
        assert!(!v.is_defeated);
    }

    #[test]
    fn game_state_volkare_serde_defaults_and_skips_none() {
        let state = create_solo_game(1, Hero::Arythea);
        assert!(state.volkare.is_none());
        let mut json = serde_json::to_value(&state).unwrap();
        assert!(
            json.get("volkare").is_none(),
            "volkare: None must be omitted from serialized GameState"
        );
        json.as_object_mut().unwrap().remove("volkare");
        let restored: GameState = serde_json::from_value(json).unwrap();
        assert!(restored.volkare.is_none());
    }

    #[test]
    fn volkare_deck_composition_standard_counts_and_contents() {
        let config = VolkareDeckConfig::standard(Hero::Tovak, 18, vec![ExpansionId::LostLegion]);
        let mut rng = RngState::new(42);
        let deck = compose_volkare_deed_deck(&config, &mut rng);

        assert_eq!(deck.len(), 16 + 4 + 18);

        // Verify multiset matches Tovak's 16 Lost Legion basic actions + 4 competitive spells + 18 wounds.
        let mut expected = build_starting_deck_for_expansions(Hero::Tovak, &[ExpansionId::LostLegion]);
        assert!(expected.iter().any(|c| c.as_str() == CARD_TOVAK_COLD_TOUGHNESS));
        assert!(expected.iter().any(|c| c.as_str() == CARD_TOVAK_INSTINCT));
        assert!(!expected.iter().any(|c| c.as_str() == CARD_DETERMINATION));
        assert!(!expected.iter().any(|c| c.as_str() == CARD_IMPROVISATION));
        expected.extend(COMPETITIVE_SPELL_IDS.iter().map(|&id| CardId::from(id)));
        expected.extend(std::iter::repeat_with(|| CardId::from(CARD_WOUND)).take(18));

        let mut actual_sorted = deck.clone();
        actual_sorted.sort_by(|a, b| a.as_str().cmp(b.as_str()));
        expected.sort_by(|a, b| a.as_str().cmp(b.as_str()));
        assert_eq!(actual_sorted, expected);

        // Custom composition: omit competitive spells and append extra cards.
        let custom = VolkareDeckConfig {
            hero: Hero::Arythea,
            enabled_expansions: Vec::new(),
            include_competitive_spells: false,
            wound_count: 3,
            extra_cards: vec![CardId::from(CARD_FIREBALL)],
        };
        let custom_deck = compose_volkare_deed_deck(&custom, &mut rng);
        assert_eq!(custom_deck.len(), 16 + 3 + 1);
        for spell_id in COMPETITIVE_SPELL_IDS {
            assert!(!custom_deck.iter().any(|c| c.as_str() == spell_id));
        }
        assert_eq!(
            custom_deck
                .iter()
                .filter(|c| c.as_str() == CARD_FIREBALL)
                .count(),
            1
        );
        assert_eq!(
            custom_deck.iter().filter(|c| c.as_str() == CARD_WOUND).count(),
            3
        );

        // init_volkare_deed_deck returns false without advancing RNG when Volkare is absent.
        let mut state = create_solo_game(7, Hero::Arythea);
        let rng_before = state.rng;
        assert!(!init_volkare_deed_deck(&mut state, &config));
        assert_eq!(state.rng, rng_before);

        // When Volkare is present, init populates deed_deck and clears prior discard.
        spawn_volkare(&mut state, None, VolkareMovementMode::Moving);
        state
            .volkare
            .as_mut()
            .unwrap()
            .deed_discard
            .push(CardId::from(CARD_WOUND));
        assert!(init_volkare_deed_deck(&mut state, &config));
        let v = state.volkare.as_ref().unwrap();
        assert_eq!(v.deed_deck.len(), 38);
        assert!(v.deed_discard.is_empty());
    }

    #[test]
    fn volkare_deck_shuffle_is_deterministic_and_non_trivial() {
        let config = VolkareDeckConfig::standard(Hero::Tovak, 18, vec![ExpansionId::LostLegion]);

        let mut rng_a = RngState::new(100);
        let mut rng_b = RngState::new(100);
        let mut rng_c = RngState::new(200);

        let deck_a = compose_volkare_deed_deck(&config, &mut rng_a);
        let deck_b = compose_volkare_deed_deck(&config, &mut rng_b);
        let deck_c = compose_volkare_deed_deck(&config, &mut rng_c);

        assert_eq!(deck_a, deck_b);
        assert_eq!(rng_a, rng_b);
        assert_ne!(deck_a, deck_c);

        // Must differ from the unshuffled concatenation order.
        let mut unshuffled = build_starting_deck_for_expansions(Hero::Tovak, &[ExpansionId::LostLegion]);
        unshuffled.extend(COMPETITIVE_SPELL_IDS.iter().map(|&id| CardId::from(id)));
        unshuffled.extend(std::iter::repeat_with(|| CardId::from(CARD_WOUND)).take(18));
        assert_ne!(deck_a, unshuffled);
    }

    #[test]
    fn volkare_flip_moves_top_card_to_discard_and_classifies() {
        assert_eq!(classify_volkare_card(CARD_BANNER_OF_COMMAND), None);
        assert_eq!(classify_volkare_card(UNKNOWN_CARD_ID), None);

        let mut state = setup_solo_volkare_game(12, VolkareMovementMode::Moving);
        state.volkare.as_mut().unwrap().deed_deck = vec![
            CardId::from(CARD_WOUND),
            CardId::from(CARD_MARCH),
            CardId::from(CARD_BLOOD_RAGE),
            CardId::from(CARD_MANA_CLAIM),
        ];

        let f1 = flip_volkare_card(&mut state).unwrap();
        assert_eq!(
            f1,
            VolkareFlippedCard {
                card_id: CardId::from(CARD_WOUND),
                action: VolkareCardAction::Wound,
            }
        );
        let f2 = flip_volkare_card(&mut state).unwrap();
        assert_eq!(
            f2,
            VolkareFlippedCard {
                card_id: CardId::from(CARD_MARCH),
                action: VolkareCardAction::Action {
                    color: BasicManaColor::Green,
                },
            }
        );
        let f3 = flip_volkare_card(&mut state).unwrap();
        assert_eq!(
            f3,
            VolkareFlippedCard {
                card_id: CardId::from(CARD_BLOOD_RAGE),
                action: VolkareCardAction::Action {
                    color: BasicManaColor::Red,
                },
            }
        );
        let f4 = flip_volkare_card(&mut state).unwrap();
        assert_eq!(
            f4,
            VolkareFlippedCard {
                card_id: CardId::from(CARD_MANA_CLAIM),
                action: VolkareCardAction::Spell {
                    color: BasicManaColor::Blue,
                },
            }
        );
        assert_eq!(flip_volkare_card(&mut state), None);

        let v = state.volkare.as_ref().unwrap();
        assert!(v.deed_deck.is_empty());
        assert_eq!(
            v.deed_discard,
            vec![
                CardId::from(CARD_WOUND),
                CardId::from(CARD_MARCH),
                CardId::from(CARD_BLOOD_RAGE),
                CardId::from(CARD_MANA_CLAIM),
            ]
        );

        // Unclassifiable top card (artifact) is discarded and returns None without wedging cards behind it.
        state.volkare.as_mut().unwrap().deed_deck = vec![
            CardId::from(CARD_BANNER_OF_COMMAND),
            CardId::from(CARD_MARCH),
        ];
        assert_eq!(flip_volkare_card(&mut state), None);
        assert_eq!(
            state.volkare.as_ref().unwrap().deed_deck,
            vec![CardId::from(CARD_MARCH)]
        );
        assert_eq!(
            state.volkare.as_ref().unwrap().deed_discard.last(),
            Some(&CardId::from(CARD_BANNER_OF_COMMAND))
        );
        assert_eq!(
            flip_volkare_card(&mut state),
            Some(VolkareFlippedCard {
                card_id: CardId::from(CARD_MARCH),
                action: VolkareCardAction::Action {
                    color: BasicManaColor::Green,
                },
            })
        );

        // Static, defeated, and absent Volkare return None without mutating deck.
        state.volkare.as_mut().unwrap().deed_deck = vec![CardId::from(CARD_MARCH)];
        state.volkare.as_mut().unwrap().movement_mode = VolkareMovementMode::Static;
        assert_eq!(flip_volkare_card(&mut state), None);
        assert_eq!(state.volkare.as_ref().unwrap().deed_deck.len(), 1);

        state.volkare.as_mut().unwrap().movement_mode = VolkareMovementMode::Moving;
        state.volkare.as_mut().unwrap().is_defeated = true;
        assert_eq!(flip_volkare_card(&mut state), None);
        assert_eq!(state.volkare.as_ref().unwrap().deed_deck.len(), 1);

        state.volkare = None;
        assert_eq!(flip_volkare_card(&mut state), None);
    }

    #[test]
    fn volkare_prelude_rerolls_matching_source_die_and_rolls_on_wound() {
        // 1. Day: prefers exact color over earlier Gold die; falls back to Gold when exact absent.
        let mut state = setup_solo_volkare_game(31, VolkareMovementMode::Moving);
        state.time_of_day = TimeOfDay::Day;
        state.source.dice = vec![
            make_source_die(DIE_0, ManaColor::Gold, false),
            make_source_die(DIE_1, ManaColor::Red, false),
            make_source_die(DIE_2, ManaColor::Green, false),
        ];
        state.volkare.as_mut().unwrap().deed_deck = vec![
            CardId::from(CARD_RAGE),       // Red Action -> prefers DIE_1 (Red) over DIE_0 (Gold)
            CardId::from(CARD_MANA_CLAIM), // Blue Spell -> no Blue in Source -> falls back to DIE_0 (Gold)
        ];

        let mut expected_rng = state.rng;
        let expected_die_1_color = ManaColor::roll(&mut expected_rng);
        let d1 = resolve_volkare_card_prelude(&mut state);
        assert_eq!(
            d1,
            Some(VolkareTurnDirective::Action {
                card_id: CardId::from(CARD_RAGE),
                color: BasicManaColor::Red,
                rerolled_die_id: Some(SourceDieId::from(DIE_1)),
            })
        );
        assert_eq!(state.source.dice[0].color, ManaColor::Gold);
        assert_eq!(state.source.dice[1].color, expected_die_1_color);
        assert_eq!(
            state.source.dice[1].is_depleted,
            crate::mana::is_depleted_for_time(expected_die_1_color, TimeOfDay::Day)
        );
        assert_eq!(state.source.dice[2].color, ManaColor::Green);
        assert_eq!(state.rng, expected_rng);

        // Set DIE_1 to White so Blue is definitely absent, leaving DIE_0 (Gold) as the Day fallback.
        state.source.dice[1].color = ManaColor::White;
        state.source.dice[1].is_depleted = false;
        let mut expected_rng = state.rng;
        let expected_die_0_color = ManaColor::roll(&mut expected_rng);
        let d2 = resolve_volkare_card_prelude(&mut state);
        assert_eq!(
            d2,
            Some(VolkareTurnDirective::Spell {
                card_id: CardId::from(CARD_MANA_CLAIM),
                color: BasicManaColor::Blue,
                rerolled_die_id: Some(SourceDieId::from(DIE_0)),
            })
        );
        assert_eq!(state.source.dice[0].color, expected_die_0_color);
        assert_eq!(state.rng, expected_rng);

        // 2. Night: ignores Gold even if undepleted in fixture, and skips depleted Gold too.
        state.time_of_day = TimeOfDay::Night;
        state.source.dice = vec![
            make_source_die(DIE_0, ManaColor::Gold, true),
            make_source_die(DIE_1, ManaColor::Gold, false),
            make_source_die(DIE_2, ManaColor::Black, false),
        ];
        state.volkare.as_mut().unwrap().deed_deck = vec![CardId::from(CARD_RAGE)];
        let rng_before = state.rng;
        let d_night = resolve_volkare_card_prelude(&mut state);
        assert_eq!(
            d_night,
            Some(VolkareTurnDirective::Action {
                card_id: CardId::from(CARD_RAGE),
                color: BasicManaColor::Red,
                rerolled_die_id: None,
            })
        );
        assert_eq!(state.rng, rng_before);
        assert_eq!(state.source.dice[0].color, ManaColor::Gold);
        assert_eq!(state.source.dice[1].color, ManaColor::Gold);

        // 3. Skips dice held in used_die_ids, mana_draw_die_ids, stored_mana_die, taken_by_player_id,
        //    ManaClaimSustained, and ManaCurse.
        state.time_of_day = TimeOfDay::Day;
        let player_id = state.players[0].id.clone();
        state.source.dice = vec![
            make_source_die(DIE_0, ManaColor::Red, false), // in used_die_ids
            make_source_die(DIE_1, ManaColor::Red, false), // in mana_draw_die_ids
            make_source_die(DIE_2, ManaColor::Red, false), // in stored_mana_die
            make_source_die(DIE_3, ManaColor::Red, false), // ManaClaimSustained
            make_source_die(DIE_4, ManaColor::Red, false), // ManaCurse
            SourceDie {
                id: SourceDieId::from(DIE_5),
                color: ManaColor::Gold,
                is_depleted: false,
                taken_by_player_id: Some(player_id.clone()),
            },
        ];
        state.players[0].used_die_ids.push(SourceDieId::from(DIE_0));
        state.players[0]
            .mana_draw_die_ids
            .push(SourceDieId::from(DIE_1));
        state.players[0].tactic_state.stored_mana_die = Some(StoredManaDie {
            die_id: SourceDieId::from(DIE_2),
            color: ManaColor::Red,
        });
        state.active_modifiers.push(ActiveModifier {
            id: ModifierId::from(MOD_MANA_CLAIM),
            source: ModifierSource::Card {
                card_id: CardId::from(CARD_MANA_CLAIM),
                player_id: player_id.clone(),
            },
            duration: ModifierDuration::Round,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::ManaClaimSustained {
                color: BasicManaColor::Red,
                claimed_die_id: SourceDieId::from(DIE_3),
            },
            created_at_round: 1,
            created_by_player_id: player_id.clone(),
        });
        state.active_modifiers.push(ActiveModifier {
            id: ModifierId::from(MOD_MANA_CURSE),
            source: ModifierSource::Card {
                card_id: CardId::from(CARD_MANA_CLAIM),
                player_id: player_id.clone(),
            },
            duration: ModifierDuration::Round,
            scope: ModifierScope::OtherPlayers,
            effect: ModifierEffect::ManaCurse {
                color: BasicManaColor::Red,
                claimed_die_id: SourceDieId::from(DIE_4),
                wounded_player_ids_this_turn: Vec::new(),
            },
            created_at_round: 1,
            created_by_player_id: player_id,
        });
        state.volkare.as_mut().unwrap().deed_deck = vec![CardId::from(CARD_RAGE)];
        let rng_before = state.rng;
        let d_held = resolve_volkare_card_prelude(&mut state);
        assert_eq!(
            d_held,
            Some(VolkareTurnDirective::Action {
                card_id: CardId::from(CARD_RAGE),
                color: BasicManaColor::Red,
                rerolled_die_id: None,
            })
        );
        assert_eq!(state.rng, rng_before);
        for i in 0..5 {
            assert_eq!(state.source.dice[i].color, ManaColor::Red);
        }
        assert_eq!(state.source.dice[5].color, ManaColor::Gold);

        // With a free Red die appended after all held/claimed dice, only the free die is rerolled.
        state
            .source
            .dice
            .push(make_source_die(DIE_6, ManaColor::Red, false));
        state.volkare.as_mut().unwrap().deed_deck = vec![CardId::from(CARD_RAGE)];
        let mut expected_rng = state.rng;
        let expected_die_6_color = ManaColor::roll(&mut expected_rng);
        let d_free = resolve_volkare_card_prelude(&mut state);
        assert_eq!(
            d_free,
            Some(VolkareTurnDirective::Action {
                card_id: CardId::from(CARD_RAGE),
                color: BasicManaColor::Red,
                rerolled_die_id: Some(SourceDieId::from(DIE_6)),
            })
        );
        assert_eq!(state.source.dice[6].color, expected_die_6_color);
        assert_eq!(state.rng, expected_rng);
        for i in 0..5 {
            assert_eq!(state.source.dice[i].color, ManaColor::Red);
        }
        assert_eq!(state.source.dice[5].color, ManaColor::Gold);

        // 4. Wound updates volkare.mana_die deterministically via roll_volkare_mana_die without touching Source.
        state.players[0].used_die_ids.clear();
        state.players[0].mana_draw_die_ids.clear();
        state.players[0].tactic_state.stored_mana_die = None;
        state.active_modifiers.clear();
        state.source.dice = vec![make_source_die(DIE_0, ManaColor::Red, false)];
        state.volkare.as_mut().unwrap().deed_deck = vec![CardId::from(CARD_WOUND)];
        let mut expected_rng = state.rng;
        let expected_mana = ManaColor::roll(&mut expected_rng);
        let d_wound = resolve_volkare_card_prelude(&mut state);
        assert_eq!(
            d_wound,
            Some(VolkareTurnDirective::Wound {
                card_id: CardId::from(CARD_WOUND),
                rolled_mana: expected_mana,
            })
        );
        assert_eq!(state.volkare.as_ref().unwrap().mana_die, expected_mana);
        assert_eq!(state.rng, expected_rng);
        assert_eq!(state.source.dice[0].color, ManaColor::Red);

        // 5. Empty deck on active moving Volkare returns Some(Frenzy) without touching Source or advancing RNG.
        let rng_before = state.rng;
        let d_frenzy = resolve_volkare_card_prelude(&mut state);
        assert_eq!(d_frenzy, Some(VolkareTurnDirective::Frenzy));
        assert_eq!(state.rng, rng_before);
        assert_eq!(state.source.dice[0].color, ManaColor::Red);

        // 6. Unclassifiable top card in a non-empty deck returns None (NOT Frenzy) and advances past it.
        state.volkare.as_mut().unwrap().deed_deck = vec![
            CardId::from(CARD_BANNER_OF_COMMAND),
            CardId::from(CARD_RAGE),
        ];
        let rng_before = state.rng;
        assert_eq!(resolve_volkare_card_prelude(&mut state), None);
        assert_eq!(state.rng, rng_before);
        assert_eq!(state.source.dice[0].color, ManaColor::Red);
        // Next turn flips CARD_RAGE normally (deck is not wedged).
        assert!(matches!(
            resolve_volkare_card_prelude(&mut state),
            Some(VolkareTurnDirective::Action {
                ref card_id,
                color: BasicManaColor::Red,
                rerolled_die_id: Some(_),
            }) if card_id.as_str() == CARD_RAGE
        ));

        // 7. Static, defeated, and absent Volkare return None (never Frenzy).
        state.volkare.as_mut().unwrap().movement_mode = VolkareMovementMode::Static;
        assert_eq!(resolve_volkare_card_prelude(&mut state), None);

        state.volkare.as_mut().unwrap().movement_mode = VolkareMovementMode::Moving;
        state.volkare.as_mut().unwrap().is_defeated = true;
        assert_eq!(resolve_volkare_card_prelude(&mut state), None);

        state.volkare = None;
        assert_eq!(resolve_volkare_card_prelude(&mut state), None);
    }

    #[test]
    fn volkare_deed_deck_persists_across_end_round_integration() {
        let mut state = setup_solo_volkare_game(73, VolkareMovementMode::Moving);
        state.round_phase = RoundPhase::PlayerTurns;
        state.players[0].selected_tactic = Some(TacticId::from(TACTIC_EARLY_BIRD));
        state.turn_order = vec![
            state.players[0].id.clone(),
            PlayerId::from(VOLKARE_ACTOR_ID),
        ];
        state.current_player_index = 0;

        let initial_deck = vec![
            CardId::from(CARD_MARCH),
            CardId::from(CARD_WOUND),
            CardId::from(CARD_MANA_CLAIM),
        ];
        state.volkare.as_mut().unwrap().deed_deck = initial_deck.clone();
        state.source.dice = vec![make_source_die(DIE_0, ManaColor::Green, false)];

        // Slowed Volkare (`round_order_token_flipped = true`) must NOT flip a card or reroll Source.
        state.volkare.as_mut().unwrap().round_order_token_flipped = true;
        state.players[0].hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_MARCH)];
        state.players[0].deck = vec![
            CardId::from(CARD_MARCH),
            CardId::from(CARD_MARCH),
            CardId::from(CARD_MARCH),
            CardId::from(CARD_MARCH),
        ];
        let mut undo = UndoStack::new();
        play_first_card_and_end_turn(&mut state, &mut undo, 0);
        {
            let v = state.volkare.as_ref().unwrap();
            assert!(!v.round_order_token_flipped);
            assert_eq!(v.deed_deck, initial_deck);
            assert!(v.deed_discard.is_empty());
            assert_eq!(state.source.dice[0].color, ManaColor::Green);
        }

        // Next turn: Volkare flips top card (CARD_MARCH) onto deed_discard.
        play_first_card_and_end_turn(&mut state, &mut undo, 0);
        assert_eq!(
            state.volkare.as_ref().unwrap().deed_deck,
            vec![CardId::from(CARD_WOUND), CardId::from(CARD_MANA_CLAIM)]
        );
        assert_eq!(
            state.volkare.as_ref().unwrap().deed_discard,
            vec![CardId::from(CARD_MARCH)]
        );

        // End of round must NOT reshuffle deed_discard back into deed_deck.
        crate::end_turn::end_round(&mut state);
        assert_eq!(state.round, 2);
        assert_eq!(
            state.volkare.as_ref().unwrap().deed_deck,
            vec![CardId::from(CARD_WOUND), CardId::from(CARD_MANA_CLAIM)]
        );
        assert_eq!(
            state.volkare.as_ref().unwrap().deed_discard,
            vec![CardId::from(CARD_MARCH)]
        );

        // Resume Round 2 and deplete Volkare's remaining 2 cards + one Frenzy turn.
        state.round_phase = RoundPhase::PlayerTurns;
        state.players[0].selected_tactic = Some(TacticId::from(TACTIC_EARLY_BIRD));
        state.turn_order = vec![
            state.players[0].id.clone(),
            PlayerId::from(VOLKARE_ACTOR_ID),
        ];
        state.current_player_index = 0;
        state.players[0].hand = vec![
            CardId::from(CARD_MARCH),
            CardId::from(CARD_MARCH),
            CardId::from(CARD_MARCH),
            CardId::from(CARD_MARCH),
        ];
        state.players[0].deck = vec![CardId::from(CARD_MARCH), CardId::from(CARD_MARCH)];

        play_first_card_and_end_turn(&mut state, &mut undo, 0); // flips CARD_WOUND
        play_first_card_and_end_turn(&mut state, &mut undo, 0); // flips CARD_MANA_CLAIM -> deck hits 0
        assert!(state.volkare.as_ref().unwrap().deed_deck.is_empty());
        assert_eq!(
            state.volkare.as_ref().unwrap().deed_discard,
            vec![
                CardId::from(CARD_MARCH),
                CardId::from(CARD_WOUND),
                CardId::from(CARD_MANA_CLAIM),
            ]
        );
        assert_eq!(
            state.end_of_round_announced_by, None,
            "Depleting Volkare's Deed Deck must never announce End of Round"
        );

        // Extra turn on empty deck triggers Frenzy without announcing End of Round or mutating discard.
        play_first_card_and_end_turn(&mut state, &mut undo, 0);
        assert!(state.volkare.as_ref().unwrap().deed_deck.is_empty());
        assert_eq!(state.volkare.as_ref().unwrap().deed_discard.len(), 3);
        assert_eq!(state.end_of_round_announced_by, None);
    }

    #[test]
    fn client_volkare_hides_deed_deck_and_exposes_discard() {
        let mut state = setup_solo_volkare_game(91, VolkareMovementMode::Moving);

        // Empty deed_deck / deed_discard are omitted from serialized VolkareState,
        // and legacy JSON missing them deserializes cleanly.
        let empty_json = serde_json::to_value(state.volkare.as_ref().unwrap()).unwrap();
        assert!(empty_json.get("deed_deck").is_none());
        assert!(empty_json.get("deed_discard").is_none());
        let restored: VolkareState = serde_json::from_value(empty_json).unwrap();
        assert!(restored.deed_deck.is_empty());
        assert!(restored.deed_discard.is_empty());

        // Populate deck, flip 2 cards, and verify ClientVolkareState hides deck contents.
        let config = VolkareDeckConfig::standard(Hero::Tovak, 4, vec![ExpansionId::LostLegion]);
        assert!(init_volkare_deed_deck(&mut state, &config));
        let first = flip_volkare_card(&mut state).unwrap().card_id;
        let second = flip_volkare_card(&mut state).unwrap().card_id;

        let client = crate::client_state::to_client_state(&state, &state.players[0].id);
        let client_v = client.volkare.expect("client volkare must be projected");
        assert_eq!(client_v.deed_deck_count, 22);
        assert_eq!(client_v.deed_discard, vec![first.clone(), second.clone()]);

        let client_json = serde_json::to_value(&client_v).unwrap();
        assert!(client_json.get("deedDeck").is_none());
        assert!(client_json.get("deed_deck").is_none());
        assert_eq!(client_json["deedDeckCount"], 22);
        assert_eq!(
            client_json["deedDiscard"],
            serde_json::json!([first.as_str(), second.as_str()])
        );
    }
}


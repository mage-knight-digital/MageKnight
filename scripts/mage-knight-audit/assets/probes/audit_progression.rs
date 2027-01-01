use mk_data::{
    cards::*, enemies::*, enemy_piles::enemy_id_from_token, levels::get_level_stats,
    ruins_tokens::*, scenarios::*, skills::get_hero_skill_ids, tactics::TACTIC_EARLY_BIRD,
    units::UNIT_PEASANTS,
};
use mk_engine::{
    action_pipeline::apply_checked_action, legal_actions::enumerate_legal_actions_with_undo,
    setup::*, undo::UndoStack,
};
use mk_types::{
    enums::*,
    ids::*,
    legal_action::{HigherLevelDraftAction as D, LegalAction as A},
    pending::ActivePending,
    state::*,
};

struct Game(GameState, UndoStack);
impl Game {
    fn menu(&self, i: usize) -> Vec<A> {
        enumerate_legal_actions_with_undo(&self.0, i, &self.1).actions
    }
    fn go(&mut self, i: usize, a: A) {
        println!("player {i}: {a:?}");
        let epoch = self.0.action_epoch;
        if let Err(e) = apply_checked_action(&mut self.0, &mut self.1, i, &a, epoch) {
            panic!("{e:?} on {a:?} in {:?}", self.menu(i))
        }
    }
    fn choose(&mut self, filter: impl Fn(&A) -> bool) {
        let a = self
            .menu(0)
            .into_iter()
            .find(filter)
            .unwrap_or_else(|| panic!("unexpected menu {:?}", self.menu(0)));
        self.go(0, a);
    }
}
fn first_skill() -> A {
    A::ChooseLevelUpSkill {
        from_common_pool: false,
        skill_index: 0,
    }
}
fn common() -> A {
    A::ChooseLevelUpSkill {
        from_common_pool: true,
        skill_index: 0,
    }
}
fn higher_start(seed: u32) -> Game {
    let mut cfg = full_conquest_2p();
    apply_higher_level_variant(&mut cfg, 5, None).unwrap();
    let mut s = create_multiplayer_game(
        seed,
        &[Hero::Tovak, Hero::Goldyx],
        cfg,
        SCENARIO_FULL_CONQUEST_2P,
    );
    place_initial_tiles(&mut s);
    let mut g = Game(s, UndoStack::new());
    g.go(0, first_skill());
    g
}
#[test]
fn no_personal_repick_at_level_four() {
    let mut g = higher_start(42);
    let own = g.0.offers.common_skills[0].clone();
    assert!(get_hero_skill_ids(Hero::Tovak).contains(&own.as_str()));
    assert!(!g.0.players[0].skills.contains(&own));
    println!("unchosen={own:?}, level four menu={:?}", g.menu(0));
    if g.menu(0).contains(&common()) {
        g.go(0, common());
    }
    println!("player now has {:?}", g.0.players[0].skills);
    assert!(
        !g.0.players[0].skills.contains(&own),
        "the common option must be another player's token"
    );
}
#[test]
fn control_foreign_skill_and_bottom_card() {
    let mut s = create_multiplayer_game(
        42,
        &[Hero::Tovak, Hero::Goldyx],
        lost_relic_competitive_2p(),
        SCENARIO_LOST_RELIC_COMPETITIVE_2P,
    );
    place_initial_tiles(&mut s);
    let mut g = Game(s, UndoStack::new());
    g.go(0, first_skill());
    g.choose(|a| matches!(a, A::ChooseLevelUpAdvancedAction { .. }));
    let card = g.0.offers.advanced_actions.last().unwrap().clone();
    let skill = g.0.offers.common_skills[0].clone();
    g.go(1, common());
    assert!(g.0.players[1].skills.contains(&skill));
    assert_eq!(g.0.players[1].deck[0], card);
}
#[test]
fn solo_dummy_addition() {
    let mut s = create_solo_game_with_scenario(
        42,
        Hero::Tovak,
        lost_relic_solo(),
        SCENARIO_LOST_RELIC_SOLO,
    );
    place_initial_tiles(&mut s);
    let dummy = s.dummy_player.as_ref().unwrap().hero;
    let mut g = Game(s, UndoStack::new());
    g.go(0, first_skill());
    g.choose(|a| matches!(a, A::ChooseLevelUpAdvancedAction { .. }));
    println!("dummy={dummy:?} common={:?}", g.0.offers.common_skills);
    assert!(g
        .0
        .offers
        .common_skills
        .iter()
        .any(|x| get_hero_skill_ids(dummy).contains(&x.as_str())));
}
// A previously visited Ruin has just one guardian remaining. Find a real tile (move Countryside8 up for quick setup)
// with the chosen token and enemy in the supply. Rig only the approach and player economy.
fn ruins(rewards: &[RuinsRewardType], occupied: bool, fame: i32) -> Game {
    let (seed,s,coord)=(1..2000).find_map(|seed|{
  let mut cfg=solo_conquest();
  apply_higher_level_variant(&mut cfg,if fame>=8{3}else{2}, None).unwrap();
  cfg.enabled_expansions=vec![mk_types::scoring::ExpansionId::LostLegion];
  let mut s=create_solo_game_with_scenario(seed,Hero::Tovak,cfg,SCENARIO_SOLO_CONQUEST);
  let n=s.map.tile_deck.countryside.iter().position(|t| *t==TileId::Countryside8)?;
  s.map.tile_deck.countryside.swap(0,n);
  place_initial_tiles(&mut s);
  let coord=s.map.hexes.values().find(|h|h.ruins_token.as_ref().is_some_and(|t|matches!(get_ruins_token(t.token_id.as_str()),Some(RuinsTokenDef::Enemy(e)) if e.rewards==rewards && e.enemy_colors.contains(&if rewards==[RuinsRewardType::Unit]{EnemyColor::Green}else{EnemyColor::Brown}))))?.coord;
  Some((seed,s,coord))
 }).unwrap();
    let mut g = Game(s, UndoStack::new());
    g.go(0, first_skill());
    if fame >= 8 {
        g.go(
            0,
            A::ResolveHigherLevelDraft {
                action: D::ClaimFreeAdvancedAction { index: 0 },
            },
        );
    }
    g.go(0, A::ResolveHigherLevelDraft { action: D::Finish });
    g.go(
        0,
        A::SelectTactic {
            tactic_id: TACTIC_EARLY_BIRD.into(),
        },
    );
    let s = &mut g.0;
    let unit = rewards == [RuinsRewardType::Unit];
    let (pile, color, id) = if unit {
        (
            &mut s.enemy_tokens.green_draw,
            EnemyColor::Green,
            ENEMY_PROWLERS,
        )
    } else {
        (
            &mut s.enemy_tokens.brown_draw,
            EnemyColor::Brown,
            ENEMY_MEDUSA,
        )
    };
    let token_id = pile.remove(
        pile.iter()
            .position(|t| enemy_id_from_token(t) == id)
            .unwrap(),
    );
    let h = s.map.hexes.get_mut(&coord.key()).unwrap();
    println!(
        "seed={seed}, hex={coord:?}, token={:?}, last enemy={token_id:?}",
        h.ruins_token
    );
    h.enemies.push(HexEnemy {
        token_id,
        color,
        is_revealed: true,
    });
    let p = &mut s.players[0];
    p.position = Some(coord);
    p.fame = fame;
    p.level = mk_data::levels::get_level_from_fame(fame);
    let stats = get_level_stats(p.level);
    p.armor = stats.armor;
    p.command_tokens = stats.command_slots;
    p.hand_limit = stats.hand_limit;
    p.deck.append(&mut p.hand);
    for id in [
        CARD_SWIFTNESS,
        CARD_SWIFTNESS,
        CARD_TRANQUILITY,
        CARD_MARCH,
        CARD_RAGE,
    ] {
        let i = p.deck.iter().position(|c| c.as_str() == id).unwrap();
        p.hand.push(p.deck.remove(i));
    }
    for _ in 0..2 {
        p.pure_mana.push(ManaToken {
            color: ManaColor::White,
            source: ManaTokenSource::Crystal,
            cannot_power_spells: false,
        });
    }
    if occupied {
        let i = s
            .decks
            .unit_deck
            .iter()
            .position(|x| x.as_str() == UNIT_PEASANTS)
            .unwrap();
        p.units.push(PlayerUnit {
            instance_id: UnitInstanceId::from(UNIT_PEASANTS),
            unit_id: s.decks.unit_deck.remove(i),
            level: 1,
            state: UnitState::Ready,
            wounded: false,
            poisoned: false,
            used_resistance_this_combat: false,
            used_ability_indices: vec![],
            mana_token: None,
        });
    }
    g.go(0, A::EnterSite);
    g.go(0, A::SubsetSelect { index: 0 });
    for _ in 0..if unit { 1 } else { 2 } {
        g.choose(
            |a| matches!(a,A::PlayCardPowered{card_id,..} if card_id.as_str()==CARD_SWIFTNESS),
        );
        while g
            .menu(0)
            .iter()
            .any(|a| matches!(a, A::ResolveChoice { .. }))
        {
            g.go(0, A::ResolveChoice { choice_index: 0 });
        }
    }
    println!(
        "combat {:?} {} artifacts",
        g.0.combat
            .as_ref()
            .map(|c| (c.combat_context, c.combat_hex_coord)),
        g.0.decks.artifact_deck.len()
    );
    g.go(0, A::ResolveAttack);
    while g.0.combat.is_some() {
        g.go(0, A::EndCombatPhase)
    }
    println!(
        "post: {:?} artifacts={} deck={:?}",
        g.0.map.hexes[&coord.key()],
        g.0.decks.artifact_deck.len(),
        g.0.players[0].deck
    );
    println!(
        "fame={} level={} prompt={:?} menu={:?}",
        g.0.players[0].fame,
        g.0.players[0].level,
        g.0.players[0].pending,
        g.menu(0)
    );
    g
}
#[test]
fn unit_reward_new_command_slot() {
    let mut g = ruins(&[RuinsRewardType::Unit], true, 6);
    assert_eq!(g.0.players[0].fame, 8);
    if !g
        .menu(0)
        .iter()
        .any(|a| matches!(a, A::SelectReward { .. }))
    {
        assert!(
            g.menu(0).iter().all(|a| matches!(
                a,
                A::DisbandUnitForReward { .. } | A::ForfeitUnitReward | A::Undo
            )),
            "new defer path? recheck"
        );
        g.go(0, A::ForfeitUnitReward);
        g.go(0, A::EndTurn);
    } else {
        g.choose(|a| matches!(a, A::SelectReward { .. }));
        g.go(0, A::EndTurn);
    }
    let p = &g.0.players[0];
    println!(
        "after end, command={} units={:?}",
        p.command_tokens, p.units
    );
    assert_eq!(p.command_tokens, 2);
    assert_eq!(
        p.units.len(),
        2,
        "player must have a route to keep both units"
    );
}
#[test]
fn control_no_new_command_slot() {
    let g = ruins(&[RuinsRewardType::Unit], true, 5);
    assert_eq!(g.0.players[0].fame, 7);
    assert!(g.menu(0).contains(&A::ForfeitUnitReward));
    assert!(g
        .menu(0)
        .iter()
        .any(|a| matches!(a, A::DisbandUnitForReward { .. })));
}
#[test]
fn unit_reward_before_turn_end() {
    let mut g = ruins(&[RuinsRewardType::Unit], false, 6);
    g.choose(|a| matches!(a, A::SelectReward { .. }));
    println!(
        "before end, new unit={:?}, available={:?}",
        g.0.players[0].units,
        g.menu(0)
    );
    assert!(g.0.players[0].units.is_empty());
}
fn artifact_choices(g: &Game) -> (usize, usize) {
    match g.0.players[0].pending.active.as_ref().unwrap() {
        ActivePending::ArtifactSelection(s) => (s.choices.len(), s.keep_count),
        p => panic!("{p:?}"),
    }
}
#[test]
fn double_artifact_draft() {
    use RuinsRewardType::Artifact;
    let mut g = ruins(&[Artifact, Artifact], false, 8);
    let first = artifact_choices(&g);
    g.choose(|a| matches!(a, A::SelectArtifact { .. }));
    println!("second draft={:?}", g.0.players[0].pending);
    assert_eq!(first, (3, 2), "must be able to take both top two cards");
}
#[test]
fn control_single_artifact_draft() {
    let g = ruins(&[RuinsRewardType::Artifact], false, 8);
    assert_eq!(artifact_choices(&g), (2, 1));
}
#[test]
fn same_turn_reward_draw() {
    let mut g = ruins(&[RuinsRewardType::Artifact], false, 8);
    let next = g.0.players[0].deck[0].clone();
    g.choose(|a| matches!(a, A::SelectArtifact { .. }));
    let reward = g.0.players[0].deck[0].clone();
    g.choose(|a| matches!(a,A::PlayCardBasic{card_id,..}if card_id.as_str()==CARD_TRANQUILITY));
    if g.menu(0)
        .iter()
        .any(|a| matches!(a, A::ResolveChoice { .. }))
    {
        g.choose(|a| matches!(a, A::ResolveChoice { .. }));
    }
    println!(
        "expected draw={next:?}, reward={reward:?}, hand={:?}, menu={:?}",
        g.0.players[0].hand,
        g.menu(0)
    );
    assert_eq!(g.0.players[0].hand.last(), Some(&next));
}

// The player reached 7 Fame on a prior turn, with normal level-2 stats.
// Two forks take the same hit. One spends 2 Move to explore before challenging.
fn exploration_hit(explore: bool) -> u32 {
    use mk_types::hex::HexCoord;
    let mut g = (0..300)
        .find_map(|seed| {
            let mut s = create_solo_game(seed, Hero::Tovak);
            place_initial_tiles(&mut s);
            let enemy = s
                .map
                .hexes
                .get(&HexCoord::new(3, -3).key())?
                .enemies
                .first()?;
            if enemy_id_from_token(&enemy.token_id) != ENEMY_WOLF_RIDERS {
                return None;
            }
            if !s.players[0].hand.iter().any(|c| c.as_str() == CARD_MARCH) {
                return None;
            }
            println!("First Recon seed {seed}, wolf riders at (3,-3)");
            Some(Game(s, UndoStack::new()))
        })
        .unwrap();
    g.go(
        0,
        A::SelectTactic {
            tactic_id: TACTIC_EARLY_BIRD.into(),
        },
    );
    let p = &mut g.0.players[0];
    p.position = Some(HexCoord::new(2, -3));
    p.level = 2;
    p.fame = 7;
    assert_eq!(p.armor, 2);
    g.choose(|a| matches!(a,A::PlayCardBasic{card_id,..}if card_id.as_str()==CARD_MARCH));
    if explore {
        g.choose(|a| matches!(a, A::Explore { .. }));
    }
    g.go(
        0,
        A::ChallengeRampaging {
            hex: HexCoord::new(3, -3),
        },
    );
    for _ in 0..3 {
        g.go(0, A::EndCombatPhase);
    }
    let p = &g.0.players[0];
    assert_eq!(g.0.combat.as_ref().unwrap().phase, CombatPhase::Attack);
    println!(
        "explore={explore} fame={} level={} armor={} wounds={:?}",
        p.fame, p.level, p.armor, p.wounds_received_this_turn
    );
    p.wounds_received_this_turn.hand
}
#[test]
fn control_hit_at_seven() {
    assert_eq!(exploration_hit(false), 2);
}
#[test]
fn explore_cannot_reduce_same_turn_damage() {
    assert_eq!(exploration_hit(true), 2);
}

fn natural_exploration(seed: u32) -> Option<Game> {
    use mk_types::hex::HexCoord;
    let mut cfg = first_reconnaissance();
    apply_higher_level_variant(&mut cfg, 2, None).unwrap();
    let mut s =
        create_solo_game_with_scenario(seed, Hero::Tovak, cfg, SCENARIO_FIRST_RECONNAISSANCE);
    place_initial_tiles(&mut s);
    let wolf = HexCoord::new(3, -3);
    let foe = HexCoord::new(1, -4);
    if enemy_id_from_token(&s.map.hexes[&wolf.key()].enemies.first()?.token_id) != ENEMY_WOLF_RIDERS
    {
        return None;
    }
    let earlier = enemy_id_from_token(&s.map.hexes[&foe.key()].enemies.first()?.token_id);
    if !matches!(
        earlier.as_str(),
        ENEMY_CURSED_HAGS | ENEMY_WOLF_RIDERS | ENEMY_ORC_WAR_BEASTS
    ) {
        return None;
    }
    let mut g = Game(s, UndoStack::new());
    println!("seed {seed} first {earlier}");
    g.go(0, first_skill());
    g.go(0, A::ResolveHigherLevelDraft { action: D::Finish });
    g.go(
        0,
        A::SelectTactic {
            tactic_id: mk_data::tactics::TACTIC_GREAT_START.into(),
        },
    );
    let march = |g: &mut Game, want: u32| -> Option<()> {
        while g.0.players[0].move_points < want {
            let menu = g.menu(0);
            let a=menu.iter().find(|a|matches!(a,A::PlayCardPowered{card_id,..}if matches!(card_id.as_str(),CARD_MARCH|CARD_STAMINA)))
   .or_else(||menu.iter().find(|a|matches!(a,A::PlayCardBasic{card_id,..}if matches!(card_id.as_str(),CARD_MARCH|CARD_STAMINA|CARD_SWIFTNESS))))
   .or_else(||menu.iter().find(|a|matches!(a,A::PlayCardSideways{card_id,..} if card_id.as_str()!=CARD_RAGE)))?;
            g.go(0, a.clone());
            if g.menu(0).contains(&A::ResolveChoice { choice_index: 0 }) {
                g.go(0, A::ResolveChoice { choice_index: 0 });
            }
        }
        Some(())
    };
    march(&mut g, 7)?;
    for (q, r, cost) in [(0, -1, 2), (1, -2, 2), (1, -3, 3)] {
        g.go(
            0,
            A::Move {
                target: HexCoord::new(q, r),
                cost,
            },
        );
    }
    g.go(0, A::EndTurn);
    if !g.menu(0).contains(&A::ChallengeRampaging { hex: foe }) {
        return None;
    }
    g.go(0, A::ChallengeRampaging { hex: foe });
    for _ in 0..3 {
        g.go(0, A::EndCombatPhase);
    }
    g.go(0, A::SubsetSelect { index: 0 });
    while !g.menu(0).contains(&A::ResolveAttack) {
        let menu = g.menu(0);
        let a = menu
            .iter()
            .find(|a| matches!(a,A::PlayCardPowered{card_id,..} if card_id.as_str()==CARD_RAGE))
            .or_else(|| {
                menu.iter().find(
                    |a| matches!(a,A::PlayCardBasic{card_id,..} if card_id.as_str()==CARD_RAGE),
                )
            })
            .or_else(|| {
                menu.iter()
                    .find(|a| matches!(a, A::PlayCardSideways { .. }))
            })?;
        g.go(0, a.clone());
        if g.menu(0).contains(&A::ResolveChoice { choice_index: 0 }) {
            g.go(0, A::ResolveChoice { choice_index: 0 });
        }
    }
    g.go(0, A::ResolveAttack);
    if g.0.combat.is_some() {
        g.go(0, A::EndCombatPhase);
    }
    g.go(0, A::EndTurn);
    if let Some(a) = g
        .menu(0)
        .into_iter()
        .find(|a| matches!(a, A::ResolveGladeWound { .. }))
    {
        g.go(0, a);
    }
    assert_eq!(g.0.players[0].fame, 7);
    march(&mut g, 4)?;
    g.go(
        0,
        A::Move {
            target: HexCoord::new(2, -3),
            cost: 2,
        },
    );
    Some(g)
}
#[test]
fn explore_natural() {
    let g = (0..3000).find_map(natural_exploration).unwrap();
    for explore in [false, true] {
        let mut h = Game(g.0.clone(), g.1.clone());
        if explore {
            h.choose(|a| matches!(a, A::Explore { .. }));
        }
        h.go(
            0,
            A::ChallengeRampaging {
                hex: mk_types::hex::HexCoord::new(3, -3),
            },
        );
        for _ in 0..3 {
            h.go(0, A::EndCombatPhase);
        }
        let p = &h.0.players[0];
        println!(
            "explore={explore}, fame={} level={} armor={} wounds={:?}",
            p.fame, p.level, p.armor, p.wounds_received_this_turn
        );
        assert_eq!(p.wounds_received_this_turn.hand, 2);
    }
}

// Two complete first-turn fights. The compact map is checked by the same
// configuration validator as other custom maps. No game state is patched.
fn bow_ruins(unit: bool) -> Game {
    use mk_types::hex::HexCoord;
    let (seed, level, artifact, first, second, n) = if unit {
        (8462, 4, 0, (1, -1, 3), (2, -2, 2), 4)
    } else {
        (8818, 9, 1, (0, -1, 2), (1, -2, 3), 8)
    };
    let mut cfg = solo_conquest();
    apply_higher_level_variant(&mut cfg, level, Some(12)).unwrap();
    cfg.enabled_expansions = vec![mk_types::scoring::ExpansionId::LostLegion];
    validate_and_apply_custom_map(
        &mut cfg,
        &CustomMapConfig {
            map_shape: None,
            countryside_tile_count: Some(2),
            core_tile_count: Some(0),
            city_tile_count: Some(1),
        },
    )
    .unwrap();
    let mut s =
        try_create_solo_game_with_scenario(seed, Hero::Tovak, cfg, SCENARIO_SOLO_CONQUEST).unwrap();
    place_initial_tiles(&mut s);
    let mut g = Game(s, UndoStack::new());
    for _ in 0..level / 2 {
        g.go(0, first_skill());
    }
    for _ in 0..(level - 1) / 2 {
        g.go(
            0,
            A::ResolveHigherLevelDraft {
                action: D::ClaimFreeAdvancedAction { index: 0 },
            },
        );
    }
    g.go(
        0,
        A::ResolveHigherLevelDraft {
            action: D::BuyArtifact { index: artifact },
        },
    );
    if unit {
        for _ in 0..2 {
            g.go(
                0,
                A::ResolveHigherLevelDraft {
                    action: D::BuyUnit { index: 0 },
                },
            );
        }
    }
    g.go(0, A::ResolveHigherLevelDraft { action: D::Finish });
    g.go(
        0,
        A::SelectTactic {
            tactic_id: mk_data::tactics::TACTIC_GREAT_START.into(),
        },
    );
    if !unit {
        g.go(
            0,
            A::UseSkill {
                skill_id: mk_data::skills::SKILL_TOVAK_MOTIVATION.into(),
            },
        );
    }
    g.choose(|a| matches!(a,A::PlayCardPowered{card_id,..} if card_id.as_str()==CARD_STAMINA));
    if g.menu(0).contains(&A::ResolveChoice { choice_index: 0 }) {
        g.go(0, A::ResolveChoice { choice_index: 0 });
    }
    g.go(
        0,
        A::Move {
            target: HexCoord::new(first.0, first.1),
            cost: first.2,
        },
    );
    if unit {
        g.choose(
            |a| matches!(a,A::PlayCardSideways{card_id,..} if card_id.as_str()==CARD_TRANQUILITY),
        );
    } else {
        g.choose(|a| matches!(a,A::PlayCardBasic{card_id,..} if card_id.as_str()==CARD_SWIFTNESS));
    }
    let target = HexCoord::new(second.0, second.1);
    g.go(
        0,
        A::Move {
            target,
            cost: second.2,
        },
    );
    println!(
        "seed={seed} before fight, token={:?} units={:?}, fame={}",
        g.0.map.hexes[&target.key()].ruins_token,
        g.0.players[0].units,
        g.0.players[0].fame
    );
    g.go(0, A::EnterSite);
    println!(
        "enemies={:?}",
        g.0.combat
            .as_ref()
            .unwrap()
            .enemies
            .iter()
            .map(|e| e.enemy_id.clone())
            .collect::<Vec<_>>()
    );
    g.choose(
        |a| matches!(a,A::PlayCardBasic{card_id,..} if card_id.as_str()==CARD_BOW_OF_STARSDAWN),
    );
    for i in 0..n {
        g.go(0, A::SubsetSelect { index: i });
    }
    assert_eq!(
        g.0.players[0].combat_accumulator.attack.ranged,
        n as u32 * 2
    );
    for i in 0..2 {
        g.go(0, A::SubsetSelect { index: i });
    }
    g.go(0, A::ResolveAttack);
    g.go(0, A::EndCombatPhase);
    assert!(
        g.0.map.hexes[&target.key()]
            .site
            .as_ref()
            .unwrap()
            .is_conquered
    );
    println!(
        "after conquest fame={} level={} pending={:?} menu={:?}",
        g.0.players[0].fame,
        g.0.players[0].level,
        g.0.players[0].pending,
        g.menu(0)
    );
    g
}
#[test]
fn natural_unit_reward() {
    let mut g = bow_ruins(true);
    assert_eq!(g.0.players[0].fame, 23);
    assert_eq!(g.0.players[0].units.len(), 2);
    let menu = g.menu(0);
    let forced_loss = menu.iter().all(|a| {
        matches!(
            a,
            A::DisbandUnitForReward { .. } | A::ForfeitUnitReward | A::Undo
        )
    });
    if forced_loss {
        g.go(0, A::ForfeitUnitReward);
        g.go(0, A::EndTurn);
        println!(
            "command={} units={}",
            g.0.players[0].command_tokens,
            g.0.players[0].units.len()
        );
        assert_eq!(g.0.players[0].command_tokens, 3);
    }
    assert!(
        !forced_loss,
        "Level 5 entitles the player to postpone recruitment and keep both Units"
    );
}
#[test]
fn natural_double_artifact() {
    let mut g = bow_ruins(false);
    if g.menu(0).contains(&A::EndTurn) {
        g.go(0, A::EndTurn);
    }
    let first = artifact_choices(&g);
    g.choose(|a| matches!(a, A::SelectArtifact { .. }));
    println!("after selecting the top card {:?}", g.0.players[0].pending);
    assert_eq!(first, (3, 2), "keep two from the top three in one draft");
}

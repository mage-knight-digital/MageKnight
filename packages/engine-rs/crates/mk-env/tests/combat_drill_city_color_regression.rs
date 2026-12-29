use mk_data::cards::{CARD_MARCH, CARD_STAMINA, CARD_SWIFTNESS};
use mk_data::enemies::{ENEMY_GUARDSMEN, ENEMY_ICE_MAGES};
use mk_data::scenarios::SCENARIO_SOLO_CONQUEST;
use mk_data::units::UNIT_UTEM_CROSSBOWMEN;
use mk_data::enemy_piles::format_enemy_token_id;
use mk_env::{HeroSelection, TrainingScenario, VecEnv, VecEnvConfig};
use mk_types::enums::{BasicManaColor, Hero};

fn run_combat_drill_to_end(
    city_color: Option<BasicManaColor>,
    enemy_token: &str,
    units: Option<Vec<String>>,
    combat_oracle: bool,
) -> (i32, i32) {
    let cards = vec![
        CARD_MARCH.to_string(),
        CARD_MARCH.to_string(),
        CARD_SWIFTNESS.to_string(),
        CARD_STAMINA.to_string(),
    ];
    let scenario = TrainingScenario::CombatDrill {
        enemy_tokens: vec![enemy_token.to_string()],
        is_fortified: false,
        hand_override: Some(cards.clone()),
        extra_cards: Some(cards),
        units,
        skills: None,
        crystals: None,
        player_level: None,
        city_color,
    };

    let mut env = VecEnv::try_new(VecEnvConfig {
        num_envs: 1,
        base_seed: 42,
        hero_selection: HeroSelection::Fixed(Hero::Arythea),
        max_steps: 50,
        scenario_id: SCENARIO_SOLO_CONQUEST.to_string(),
        scenario,
        combat_oracle,
        ..VecEnvConfig::default()
    })
    .expect("CombatDrill should initialize");

    loop {
        let counts = env.action_counts();
        let action: i32 = if combat_oracle {
            0
        } else {
            counts[0].saturating_sub(1)
        };
        let step = env.step_batch(&[action]);
        if step.dones[0] {
            return (step.fames[0], step.wound_counts[0]);
        }
    }
}

#[test]
fn combat_drill_white_city_color_adds_one_armor_in_combat() {
    // Guardsmen have base armor 7. Utem Crossbowmen (max Attack 3) + 4 sideways cards (4)
    // yield exactly 7 max attack, which defeats Guardsmen without a White city bonus
    // but must fail against White city (+1 armor = 8).
    let guardsmen_token = format_enemy_token_id(ENEMY_GUARDSMEN, 1);
    let (fame_no_city, _) = run_combat_drill_to_end(
        None,
        &guardsmen_token,
        Some(vec![UNIT_UTEM_CROSSBOWMEN.to_string()]),
        true,
    );
    assert_eq!(fame_no_city, 3, "baseline Guardsmen (armor 7) should be defeated by 7 attack");

    let (fame_white_city, _) = run_combat_drill_to_end(
        Some(BasicManaColor::White),
        &guardsmen_token,
        Some(vec![UNIT_UTEM_CROSSBOWMEN.to_string()]),
        true,
    );
    assert_eq!(
        fame_white_city, 0,
        "White city (+1 armor -> 8) must prevent 7 max attack from defeating Guardsmen"
    );
}

#[test]
fn combat_drill_blue_city_color_adds_two_ice_attack_in_combat() {
    // Ice Mages have base Ice Attack 5. Unblocked against armor 2:
    // without Blue city -> ceil(5/2) = 3 wounds; with Blue city (+2 Ice) -> ceil(7/2) = 4 wounds.
    let ice_mages_token = format_enemy_token_id(ENEMY_ICE_MAGES, 1);
    let (_, wounds_no_city) = run_combat_drill_to_end(None, &ice_mages_token, None, false);
    assert_eq!(wounds_no_city, 3, "baseline Ice Mages (Ice 5) should deal 3 wounds to armor 2");

    let (_, wounds_blue_city) = run_combat_drill_to_end(
        Some(BasicManaColor::Blue),
        &ice_mages_token,
        None,
        false,
    );
    assert_eq!(
        wounds_blue_city, 4,
        "Blue city (+2 Ice attack -> 7) must deal 4 wounds to armor 2"
    );
}

use champions_engine::battle::Battle;
use champions_engine::engine::ChoiceKind;
use champions_engine::mcts::{perform_mcts, MctsChoice, MctsConfig};
use champions_engine::pokemon::MoveSlot;
use champions_engine::pokemon_set::PokemonSet;
use champions_engine::prng::PrngSeed;
use champions_engine::stats::{default_ivs, Nature, StatsTable};
use champions_engine::types::{GameType, SideId};

fn build_set(species: &str, moves: &[&str]) -> PokemonSet {
    PokemonSet {
        name: species.to_string(),
        species: species.to_string(),
        ability: "Static".to_string(),
        moves: moves.iter().map(|m| (*m).to_string()).collect(),
        level: 50,
        nature: Nature::Hardy,
        evs: StatsTable::default(),
        ivs: default_ivs(),
        ..Default::default()
    }
}

fn make_battle() -> Battle {
    let mut battle = champions_engine::battle::create_champions_battle(
        GameType::Singles,
        Some(PrngSeed::Gen5([1, 2, 3, 4])),
    );
    let data_dir =
        champions_engine::data_loader::find_data_dir().expect("engine data dir");
    champions_engine::data_loader::load_champions_data(&mut battle.dex, &data_dir);
    battle.set_player(
        SideId::P1,
        "P1".to_string(),
        vec![
            build_set("Pikachu", &["Thunderbolt", "Quick Attack"]),
            build_set("Pikachu", &["Thunderbolt"]),
        ],
    );
    battle.set_player(
        SideId::P2,
        "P2".to_string(),
        vec![
            build_set("Pikachu", &["Thunderbolt", "Quick Attack"]),
            build_set("Pikachu", &["Thunderbolt"]),
        ],
    );
    battle.start();
    for side in &mut battle.sides {
        side.set_active_slot(0, Some(0));
        for pokemon in &mut side.pokemon {
            let base = &pokemon.species.base_stats;
            let level = pokemon.level as u32;
            let hp_stat = ((2 * base.hp as u32 + 31) * level / 100) + level + 10;
            pokemon.maxhp = hp_stat;
            pokemon.hp = hp_stat;
            pokemon.stats.hp = hp_stat as u16;
            pokemon.stats.atk = (((2 * base.atk as u32 + 31) * level / 100) + 5) as u16;
            pokemon.stats.def = (((2 * base.def as u32 + 31) * level / 100) + 5) as u16;
            pokemon.stats.spa = (((2 * base.spa as u32 + 31) * level / 100) + 5) as u16;
            pokemon.stats.spd = (((2 * base.spd as u32 + 31) * level / 100) + 5) as u16;
            pokemon.stats.spe = (((2 * base.spe as u32 + 31) * level / 100) + 5) as u16;
            pokemon.move_slots = pokemon
                .base_moves
                .iter()
                .map(|mid| MoveSlot {
                    id: mid.clone(),
                    move_index: None,
                    move_name: mid.as_str().to_string(),
                    pp: 32,
                    maxpp: 32,
                    target: None,
                    disabled: false,
                    disabled_source: None,
                    used: false,
                })
                .collect();
        }
        side.pokemon[0].is_active = true;
    }
    battle
}

fn choice_label(battle: &Battle, side: usize, choice: &MctsChoice) -> String {
    match choice {
        MctsChoice::Singles(c) => match c {
            ChoiceKind::Move { id, mechanic } => {
                let mech = match mechanic {
                    Some(_) => " mega",
                    None => "",
                };
                format!("move {}{}", id.as_str(), mech)
            }
            ChoiceKind::Switch(roster_index) => {
                let pokemon = &battle.sides[side].pokemon[*roster_index];
                format!("switch {} ({})", roster_index + 1, pokemon.set.species)
            }
            ChoiceKind::Pass => "pass".to_string(),
        },
        MctsChoice::Doubles(actions) => format!("doubles {:?}", actions),
        MctsChoice::Team(action) => format!(
            "team leads={:?} reserves={:?}",
            action.leads, action.reserves
        ),
    }
}

fn print_result(depth: u16, battle: &Battle, result: &champions_engine::mcts::MctsResult) {
    println!("depth: {depth}");
    println!("root_side: {}", result.root_side);
    println!("iterations: {}", result.summary.iterations);
    println!("summary_max_depth: {}", result.summary.max_depth);
    println!("best_action_key: {:?}", result.best_action_key);
    println!(
        "best_action: {}",
        result
            .best_action
            .as_ref()
            .map(|choice| choice_label(battle, result.root_side, choice))
            .unwrap_or_else(|| "none".to_string())
    );
    println!();
    println!("root actions:");
    for stats in &result.root_actions {
        println!(
            "- {:<20} key={:?} visits={} total={:.4} mean={:.4}",
            choice_label(battle, result.root_side, &stats.choice),
            stats.action_key,
            stats.visits,
            stats.total_value,
            stats.mean_value
        );
    }
    println!();
}

fn main() {
    for depth in [1, 2] {
        let mut battle = make_battle();
        let result = perform_mcts(
            &mut battle,
            MctsConfig {
                root_side: 0,
                iterations: 0,
                max_depth: depth,
                ..Default::default()
            },
        )
        .expect("MCTS sample should run");

        print_result(depth, &battle, &result);
    }
}

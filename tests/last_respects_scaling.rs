//! Last Respects BP scaling tests.
//!
//! PS data/moves.ts `lastrespects.basePowerCallback` returns
//! `50 + 50 * pokemon.side.totalFainted`. Rage Fist is
//! `min(350, 50 + 50 * pokemon.timesAttacked)`. Hard Press scales
//! with target HP (`100 * hp / maxhp`).
//!
//! These tests cross-check the BP path by comparing peak damage
//! (which is linear in BP, holding everything else constant) at
//! varying levels of `side.fainted` / `timesAttacked` / target HP.

use champions_engine::battle::Battle;
use champions_engine::engine::calc_damage_range;
use champions_engine::id::Id;
use champions_engine::pokemon::PokemonHandle;
use champions_engine::pokemon_set::PokemonSet;
use champions_engine::prng::PrngSeed;
use champions_engine::stats::{Nature, StatsTable};
use champions_engine::types::{GameType, SideId};

fn make_set(species: &str, ability: &str, item: &str, moves: &[&str]) -> PokemonSet {
    PokemonSet {
        name: species.to_string(),
        species: species.to_string(),
        ability: ability.to_string(),
        item: item.to_string(),
        moves: moves.iter().map(|s| s.to_string()).collect(),
        level: 50,
        nature: Nature::Hardy,
        evs: StatsTable::default(),
        ivs: champions_engine::stats::default_ivs(),
        ..Default::default()
    }
}

fn populate_active(battle: &mut Battle) {
    battle.sides[0].set_active_slot(0, Some(0));
    battle.sides[1].set_active_slot(0, Some(0));

    for side in &mut battle.sides {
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
                .map(|mid| champions_engine::pokemon::MoveSlot {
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
    }
}

fn make_battle_team(team1: Vec<PokemonSet>, team2: Vec<PokemonSet>) -> Battle {
    let mut battle = champions_engine::battle::create_champions_battle(
        GameType::Singles,
        Some(PrngSeed::Gen5([1, 2, 3, 4])),
    );
    let data_dir = champions_engine::data_loader::find_data_dir()
        .expect("data directory not found — run tests from repo root");
    champions_engine::data_loader::load_champions_data(&mut battle.dex, &data_dir);
    battle.set_player(SideId::P1, "P1".to_string(), team1);
    battle.set_player(SideId::P2, "P2".to_string(), team2);
    battle.start();
    populate_active(&mut battle);
    battle
}

fn faint_bench_members(battle: &mut Battle, side_idx: usize, count: usize) {
    let mut fainted = 0;
    for (idx, pkmn) in battle.sides[side_idx].pokemon.iter_mut().enumerate() {
        if fainted >= count {
            break;
        }
        if pkmn.is_active || idx == 0 {
            continue;
        }
        pkmn.fainted = true;
        pkmn.hp = 0;
        fainted += 1;
    }
    assert_eq!(fainted, count, "needed {count} bench mons to faint");
}

#[test]
fn last_respects_zero_fainted_is_bp_50() {
    let attacker = make_set("Basculegion", "swiftswim", "", &["lastrespects"]);
    let filler = make_set("Pikachu", "static", "", &["thunderbolt"]);
    let target = make_set("Tyranitar", "sandstream", "", &["pound"]);
    let team1 = vec![attacker, filler.clone(), filler.clone(), filler.clone()];
    let team2 = vec![target.clone(), target];
    let b = make_battle_team(team1, team2);

    let dmg = calc_damage_range(
        &b,
        PokemonHandle::new(0, 0),
        PokemonHandle::new(1, 0),
        &Id::new("lastrespects"),
    );
    assert!(dmg.is_some(), "Last Respects should calculate damage");
    let (max_no_crit, _) = dmg.unwrap();
    assert!(max_no_crit > 0, "Last Respects with 0 fainted should still deal damage (BP 50)");
}

#[test]
fn last_respects_scales_linearly_with_fainted_teammates() {
    // BP at 0 fainted = 50, BP at 3 fainted = 200 → 4× max damage.
    let attacker = make_set("Basculegion", "swiftswim", "", &["lastrespects"]);
    let filler = make_set("Pikachu", "static", "", &["thunderbolt"]);
    let target = make_set("Tyranitar", "sandstream", "", &["pound"]);
    let team2 = vec![target.clone(), target];

    // Battle A: 0 fainted teammates.
    let team1_a = vec![
        attacker.clone(),
        filler.clone(),
        filler.clone(),
        filler.clone(),
    ];
    let b_a = make_battle_team(team1_a, team2.clone());
    let (max_a, _) = calc_damage_range(
        &b_a,
        PokemonHandle::new(0, 0),
        PokemonHandle::new(1, 0),
        &Id::new("lastrespects"),
    )
    .expect("damage at 0 fainted");

    // Battle B: 3 fainted teammates on the attacker's side.
    let team1_b = vec![
        attacker.clone(),
        filler.clone(),
        filler.clone(),
        filler.clone(),
    ];
    let mut b_b = make_battle_team(team1_b, team2.clone());
    faint_bench_members(&mut b_b, 0, 3);
    let (max_b, _) = calc_damage_range(
        &b_b,
        PokemonHandle::new(0, 0),
        PokemonHandle::new(1, 0),
        &Id::new("lastrespects"),
    )
    .expect("damage at 3 fainted");

    // BP scales 50 → 200, so max damage should ≈ 4×. Allow ±2 for
    // 4096-step rounding.
    let ratio = max_b as f64 / max_a as f64;
    // BP is exactly 4× larger; the damage ratio should be close to 4.0,
    // but at small absolute damage values the 4096-step rounding chain
    // can knock the ratio down by ~5%. Allow [3.7, 4.05] to capture
    // realistic rounding while still failing if scaling were missing
    // entirely (ratio would be 1.0).
    assert!(
        (3.7..=4.05).contains(&ratio),
        "damage ratio at 3 fainted should be ≈4× (got {ratio:.3}, max_a={max_a}, max_b={max_b})"
    );
}

#[test]
fn last_respects_does_not_bleed_across_sides() {
    // Faint teammates on the OPPOSING side; attacker's side has 0 fainted.
    // Attacker BP must remain 50.
    let attacker = make_set("Basculegion", "swiftswim", "", &["lastrespects"]);
    let filler = make_set("Pikachu", "static", "", &["thunderbolt"]);
    let target = make_set("Tyranitar", "sandstream", "", &["pound"]);
    let team1_solo = vec![
        attacker.clone(),
        filler.clone(),
        filler.clone(),
        filler.clone(),
    ];
    let team2_full = vec![
        target.clone(),
        target.clone(),
        target.clone(),
        target.clone(),
    ];
    let mut b = make_battle_team(team1_solo, team2_full);
    // Faint 3 mons on the opposing (defender) side.
    faint_bench_members(&mut b, 1, 3);

    let (max_cross_faint, _) = calc_damage_range(
        &b,
        PokemonHandle::new(0, 0),
        PokemonHandle::new(1, 0),
        &Id::new("lastrespects"),
    )
    .expect("damage when defender has fainted");

    // Same baseline as the 0-fainted case — should match within 4096-step
    // rounding (no enemy-side bleed).
    let team1_baseline = vec![
        attacker.clone(),
        filler.clone(),
        filler.clone(),
        filler.clone(),
    ];
    let team2_baseline = vec![target.clone(), target];
    let b_baseline = make_battle_team(team1_baseline, team2_baseline);
    let (max_baseline, _) = calc_damage_range(
        &b_baseline,
        PokemonHandle::new(0, 0),
        PokemonHandle::new(1, 0),
        &Id::new("lastrespects"),
    )
    .expect("baseline damage");

    let diff = (max_cross_faint as i64 - max_baseline as i64).unsigned_abs();
    assert!(
        diff <= 1,
        "Last Respects must NOT scale with the defender side's fainted count \
         (cross={max_cross_faint}, baseline={max_baseline})"
    );
}

#[test]
fn rage_fist_scales_with_times_attacked() {
    // BP at times_attacked=0 is 50; at times_attacked=3 it is 200 → 4×.
    let attacker = make_set("Annihilape", "defiant", "", &["ragefist"]);
    let target = make_set("Tyranitar", "sandstream", "", &["pound"]);
    let team1 = vec![attacker.clone(), attacker.clone()];
    let team2 = vec![target.clone(), target];
    let b_a = make_battle_team(team1.clone(), team2.clone());
    let (max_a, _) = calc_damage_range(
        &b_a,
        PokemonHandle::new(0, 0),
        PokemonHandle::new(1, 0),
        &Id::new("ragefist"),
    )
    .expect("damage at times_attacked=0");

    let mut b_b = make_battle_team(team1, team2);
    b_b.sides[0].pokemon[0].times_attacked = 3;
    let (max_b, _) = calc_damage_range(
        &b_b,
        PokemonHandle::new(0, 0),
        PokemonHandle::new(1, 0),
        &Id::new("ragefist"),
    )
    .expect("damage at times_attacked=3");

    let ratio = max_b as f64 / max_a as f64;
    assert!(
        (3.7..=4.05).contains(&ratio),
        "Rage Fist damage at times_attacked=3 should ≈4× baseline (got {ratio:.3})"
    );
}

#[test]
fn rage_fist_caps_at_350_bp() {
    // PS caps Rage Fist BP at 350 → times_attacked >= 6 should match
    // times_attacked = 6 (no further scaling).
    let attacker = make_set("Annihilape", "defiant", "", &["ragefist"]);
    let target = make_set("Tyranitar", "sandstream", "", &["pound"]);
    let team1 = vec![attacker.clone(), attacker.clone()];
    let team2 = vec![target.clone(), target];

    let mut b_six = make_battle_team(team1.clone(), team2.clone());
    b_six.sides[0].pokemon[0].times_attacked = 6;
    let (max_six, _) = calc_damage_range(
        &b_six,
        PokemonHandle::new(0, 0),
        PokemonHandle::new(1, 0),
        &Id::new("ragefist"),
    )
    .expect("times_attacked=6");

    let mut b_ten = make_battle_team(team1, team2);
    b_ten.sides[0].pokemon[0].times_attacked = 10;
    let (max_ten, _) = calc_damage_range(
        &b_ten,
        PokemonHandle::new(0, 0),
        PokemonHandle::new(1, 0),
        &Id::new("ragefist"),
    )
    .expect("times_attacked=10");

    assert_eq!(
        max_six, max_ten,
        "Rage Fist should cap at 350 BP — damage at times_attacked=6 \
         must equal damage at times_attacked=10 (got {max_six} vs {max_ten})"
    );
}

//! Deterministic heuristic evaluator. Returns `[0.0, 1.0]` from the requested side's POV.

use serde::{Deserialize, Serialize};

use crate::battle::Battle;
use crate::dex::typechart::Effectiveness;
use crate::dex::Dex;
use crate::pokemon::Pokemon;
use crate::side::Side;
use crate::stats::BoostsTable;
use crate::types::{Category, PokemonType, PokemonTypes, SideId, StatusCondition};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EvaluationBreakdown {
    pub perspective: usize,
    pub value: f32,
    pub side_scores: Vec<f32>,
}

pub fn evaluate(battle: &Battle, perspective: usize) -> f32 {
    evaluate_with_breakdown(battle, perspective).value
}

/// TP-aware variant of `evaluate`. The standard heuristic returns ~0.5 at game start
/// (full HP, identical boards), collapsing MCTS to uniform visits; this version adds
/// move-coverage, defensive pressure, speed, and bench-backup signal so the search has
/// something to differentiate on.
pub fn evaluate_team_preview(battle: &Battle, perspective: usize) -> f32 {
    if let Some(value) = terminal_value(battle, perspective) {
        return value;
    }
    if perspective >= battle.sides.len() {
        return 0.5;
    }

    let side_scores: Vec<f32> = battle
        .sides
        .iter()
        .enumerate()
        .map(|(side_idx, side)| {
            let opp = battle
                .sides
                .iter()
                .enumerate()
                .find(|(idx, _)| *idx != side_idx)
                .map(|(_, s)| s);
            evaluate_side_for_team_preview(side, opp, &battle.dex)
        })
        .collect();
    // The per-pokemon score component dominates and is identical at TP, so use a sigmoid
    // on the *difference* with a small scale (10) — a 20-point matchup edge produces
    // ~0.88 / 0.12, enough for UCB1 to concentrate visits.
    let opp_total: f32 = side_scores
        .iter()
        .enumerate()
        .filter_map(|(idx, score)| (idx != perspective).then_some(*score))
        .sum();
    let diff = side_scores[perspective] - opp_total;
    sigmoid(diff / 10.0).clamp(0.0, 1.0)
}

#[inline]
fn sigmoid(x: f32) -> f32 {
    1.0 / (1.0 + (-x).exp())
}

pub fn evaluate_with_breakdown(battle: &Battle, perspective: usize) -> EvaluationBreakdown {
    if let Some(value) = terminal_value(battle, perspective) {
        return EvaluationBreakdown {
            perspective,
            value,
            side_scores: battle
                .sides
                .iter()
                .enumerate()
                .map(|(side_idx, _)| {
                    if value == 0.5 {
                        0.0
                    } else if side_idx == perspective {
                        value
                    } else {
                        1.0 - value
                    }
                })
                .collect(),
        };
    }

    if perspective >= battle.sides.len() {
        return EvaluationBreakdown {
            perspective,
            value: 0.5,
            side_scores: Vec::new(),
        };
    }

    let side_scores: Vec<f32> = battle
        .sides
        .iter()
        .enumerate()
        .map(|(side_idx, side)| {
            let opp = battle
                .sides
                .iter()
                .enumerate()
                .find(|(idx, _)| *idx != side_idx)
                .map(|(_, s)| s);
            evaluate_side(side, opp, &battle.dex)
        })
        .collect();
    let perspective_score = side_scores[perspective].max(0.0);
    let opponent_score: f32 = side_scores
        .iter()
        .enumerate()
        .filter_map(|(idx, score)| (idx != perspective).then_some(score.max(0.0)))
        .sum();

    let value = if perspective_score + opponent_score <= f32::EPSILON {
        0.5
    } else {
        perspective_score / (perspective_score + opponent_score)
    }
    .clamp(0.0, 1.0);

    EvaluationBreakdown {
        perspective,
        value,
        side_scores,
    }
}

fn terminal_value(battle: &Battle, perspective: usize) -> Option<f32> {
    if !battle.ended {
        return None;
    }
    match battle.winner {
        Some(winner) if Some(winner) == SideId::from_index(perspective) => Some(1.0),
        Some(_) => Some(0.0),
        None => Some(0.5),
    }
}

fn evaluate_side(side: &Side, opp_side: Option<&Side>, dex: &Dex) -> f32 {
    let mut score = 0.0;
    for (roster_index, pokemon) in side.pokemon.iter().enumerate() {
        score += evaluate_pokemon(pokemon, side.current_slot(roster_index).is_some());
    }
    score += side_condition_score(side);
    if let Some(opp) = opp_side {
        score += active_matchup_score(side, opp, dex);
    }
    score
}

/// TP-specific score layered on top of `evaluate_side`: move-level offensive coverage,
/// defensive pressure, speed advantage, and STAB-based bench backup.
fn evaluate_side_for_team_preview(side: &Side, opp_side: Option<&Side>, dex: &Dex) -> f32 {
    let mut score = 0.0;
    for (roster_index, pokemon) in side.pokemon.iter().enumerate() {
        score += evaluate_pokemon(pokemon, side.current_slot(roster_index).is_some());
    }
    score += side_condition_score(side);
    if let Some(opp) = opp_side {
        score += active_matchup_score(side, opp, dex);
        score += team_preview_matchup_score(side, opp, dex);
    }
    score
}

/// Types `pokemon` would have post-mega. Does NOT mutate state.
fn mega_forme_types_if_held(pokemon: &Pokemon, dex: &Dex) -> Option<PokemonTypes> {
    if pokemon.item.is_empty() {
        return None;
    }
    let item = dex.get_item(&pokemon.item)?;
    let mega_map = item.mega_stone.as_ref()?;
    let mega_species_name = mega_map.get(&pokemon.species.name)?;
    let mega_id = crate::id::Id::new(mega_species_name);
    let mega_species = dex.get_species(&mega_id)?;
    Some(mega_species.types.iter().copied().collect())
}

/// One-mega-per-battle rule: picks the first stone-holder by slot order. Returns `None`
/// if no active holds a mega stone.
fn pick_mega_slot(actives: &[&Pokemon], dex: &Dex) -> Option<usize> {
    actives
        .iter()
        .position(|p| mega_forme_types_if_held(p, dex).is_some())
}

/// Returns post-mega types only for the chosen mega slot; bench mons and the second active
/// stay base-form (one-mega-per-side rule).
fn matchup_types_for_actives(actives: &[&Pokemon], dex: &Dex) -> Vec<PokemonTypes> {
    let mega_slot = pick_mega_slot(actives, dex);
    actives
        .iter()
        .enumerate()
        .map(|(i, p)| {
            if Some(i) == mega_slot {
                mega_forme_types_if_held(p, dex).unwrap_or_else(|| p.get_effective_types())
            } else {
                p.get_effective_types()
            }
        })
        .collect()
}

fn active_pokemon_refs(side: &Side) -> Vec<&Pokemon> {
    let mut out = Vec::new();
    for slot_idx in 0..side.active.len() {
        if let Some(p) = side.active_pokemon(slot_idx) {
            if !p.fainted {
                out.push(p);
            }
        }
    }
    out
}

fn bench_pokemon_refs(side: &Side) -> Vec<&Pokemon> {
    side.pokemon
        .iter()
        .enumerate()
        .filter(|(i, p)| !p.fainted && side.current_slot(*i).is_none())
        .map(|(_, p)| p)
        .collect()
}

fn move_coverage_delta(mult: f32, is_stab: bool) -> f32 {
    let weight = if is_stab { 1.5 } else { 1.0 };
    if mult >= 4.0 {
        4.0 * weight
    } else if mult >= 2.0 {
        2.0 * weight
    } else if mult <= 0.0 {
        // Immunity: small penalty since the move is dead weight here.
        -1.0
    } else if mult <= 0.25 {
        -1.0
    } else if mult <= 0.5 {
        -0.5
    } else {
        0.0
    }
}

fn team_preview_matchup_score(side: &Side, opp_side: &Side, dex: &Dex) -> f32 {
    let mut score = 0.0;

    let own_actives = active_pokemon_refs(side);
    let opp_actives = active_pokemon_refs(opp_side);
    if own_actives.is_empty() || opp_actives.is_empty() {
        return 0.0;
    }

    let own_types: Vec<PokemonTypes> = matchup_types_for_actives(&own_actives, dex);
    let opp_types: Vec<PokemonTypes> = matchup_types_for_actives(&opp_actives, dex);

    // Offensive coverage.
    for (i, own) in own_actives.iter().enumerate() {
        for slot in &own.move_slots {
            let mv = match dex.get_move(&slot.id) {
                Some(m) => m,
                None => continue,
            };
            if mv.category == Category::Status || mv.base_power == 0 {
                continue;
            }
            let is_stab = own_types[i].contains(&mv.move_type);
            for opp_t in &opp_types {
                let mult = type_pair_mult(dex, mv.move_type, opp_t);
                score += move_coverage_delta(mult, is_stab);
            }
        }
    }

    // Defensive pressure (mirror of offensive contribution).
    for (j, opp) in opp_actives.iter().enumerate() {
        for slot in &opp.move_slots {
            let mv = match dex.get_move(&slot.id) {
                Some(m) => m,
                None => continue,
            };
            if mv.category == Category::Status || mv.base_power == 0 {
                continue;
            }
            let is_stab = opp_types[j].contains(&mv.move_type);
            for own_t in &own_types {
                let mult = type_pair_mult(dex, mv.move_type, own_t);
                score -= move_coverage_delta(mult, is_stab);
            }
        }
    }

    // Speed advantage between active pairs (Trick Room / paralysis are not modeled here).
    for own in &own_actives {
        for opp in &opp_actives {
            if own.stats.spe > opp.stats.spe {
                score += 1.0;
            } else if own.stats.spe < opp.stats.spe {
                score -= 1.0;
            }
        }
    }

    // Bench backup via STAB types only — bench mons are kept base-form here.
    for bench in bench_pokemon_refs(side) {
        let stab_types = bench.get_effective_types();
        for opp_t in &opp_types {
            let mut best_mult = 0.0_f32;
            for &t in &stab_types {
                let mult = type_pair_mult(dex, t, opp_t);
                if mult > best_mult {
                    best_mult = mult;
                }
            }
            if best_mult >= 4.0 {
                score += 1.0;
            } else if best_mult >= 2.0 {
                score += 0.5;
            }
        }
    }

    score
}

/// Best-STAB-type effectiveness against the opposing active — a rough "do we have an SE
/// angle of attack" proxy.
fn active_matchup_score(side: &Side, opp_side: &Side, dex: &Dex) -> f32 {
    let active = match side.active.first().and_then(|a| *a) {
        Some(idx) => &side.pokemon[idx],
        None => return 0.0,
    };
    let opp_active = match opp_side.active.first().and_then(|a| *a) {
        Some(idx) => &opp_side.pokemon[idx],
        None => return 0.0,
    };
    if active.fainted || opp_active.fainted {
        return 0.0;
    }

    let attacker_types = active.get_effective_types();
    let defender_types = opp_active.get_effective_types();

    // Raw type chart only — no Scrappy / Mind's Eye / Mold Breaker.
    let mut best = 0.0_f32;
    for &atk_type in &attacker_types {
        let mult = type_pair_mult(dex, atk_type, &defender_types);
        if mult > best {
            best = mult;
        }
    }

    matchup_bonus(best)
}

fn type_pair_mult(dex: &Dex, attacking: PokemonType, defenders: &[PokemonType]) -> f32 {
    let mut mult = 1.0_f32;
    for &def in defenders {
        match dex.type_chart.effectiveness(attacking, def) {
            Effectiveness::Immune => return 0.0,
            Effectiveness::Resist => mult *= 0.5,
            Effectiveness::Neutral => {}
            Effectiveness::SuperEffective => mult *= 2.0,
        }
    }
    mult
}

/// Tuned so a 4× SE angle weighs roughly like a single +1 boost against the ~100-point
/// per-pokemon score base.
fn matchup_bonus(multiplier: f32) -> f32 {
    if multiplier >= 4.0 {
        10.0
    } else if multiplier >= 2.0 {
        5.0
    } else if multiplier >= 1.0 {
        0.0
    } else if multiplier >= 0.5 {
        -3.0
    } else if multiplier > 0.0 {
        -6.0
    } else {
        // Immunity: heavy penalty so the search prefers to switch.
        -12.0
    }
}

fn evaluate_pokemon(pokemon: &Pokemon, is_active: bool) -> f32 {
    if pokemon.fainted || pokemon.hp == 0 {
        return 0.0;
    }

    let hp_fraction = if pokemon.maxhp == 0 {
        0.0
    } else {
        pokemon.hp as f32 / pokemon.maxhp as f32
    };

    let mut score = 20.0 + 80.0 * hp_fraction;
    if is_active {
        score += 8.0 + boost_score(pokemon.boosts);
        if pokemon.trapped {
            score -= 2.0;
        }
    }
    if !pokemon.item.is_empty() {
        score += 1.5;
    }
    score -= status_penalty(pokemon.status);
    score.max(0.0)
}

fn boost_score(boosts: BoostsTable) -> f32 {
    let offensive = boosts.atk.max(0) + boosts.spa.max(0) + boosts.spe.max(0);
    let defensive = boosts.def.max(0) + boosts.spd.max(0);
    let penalties = (-boosts.atk.min(0))
        + (-boosts.def.min(0))
        + (-boosts.spa.min(0))
        + (-boosts.spd.min(0))
        + (-boosts.spe.min(0));
    (offensive as f32 * 2.0) + (defensive as f32 * 1.5) - (penalties as f32 * 1.5)
}

fn status_penalty(status: StatusCondition) -> f32 {
    match status {
        StatusCondition::None => 0.0,
        StatusCondition::Brn | StatusCondition::Par | StatusCondition::Psn => 6.0,
        StatusCondition::Tox => 8.0,
        StatusCondition::Slp | StatusCondition::Frz => 10.0,
        StatusCondition::Fnt => 100.0,
    }
}

fn side_condition_score(side: &Side) -> f32 {
    let mut score = 0.0;
    for id in side.side_conditions.keys() {
        match id.as_str() {
            "reflect" | "lightscreen" => score += 2.0,
            "auroraveil" | "tailwind" => score += 3.0,
            "stealthrock" | "stickyweb" => score -= 2.0,
            "spikes" | "toxicspikes" => score -= 1.5,
            _ => {}
        }
    }
    score
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pokemon_set::PokemonSet;
    use crate::prng::PrngSeed;
    use crate::stats::{default_ivs, Nature, StatsTable};
    use crate::types::{GameType, SideId};

    fn build_set(species: &str) -> PokemonSet {
        PokemonSet {
            name: species.to_string(),
            species: species.to_string(),
            ability: "Static".to_string(),
            moves: vec!["Thunderbolt".to_string()],
            level: 50,
            nature: Nature::Hardy,
            evs: StatsTable::default(),
            ivs: default_ivs(),
            ..Default::default()
        }
    }

    fn make_battle() -> Battle {
        let mut battle = crate::battle::create_champions_battle(
            GameType::Singles,
            Some(PrngSeed::Gen5([1, 2, 3, 4])),
        );
        let data_dir =
            crate::data_loader::find_data_dir().expect("data directory not found");
        crate::data_loader::load_champions_data(&mut battle.dex, &data_dir);
        battle.set_player(SideId::P1, "P1".to_string(), vec![build_set("Pikachu")]);
        battle.set_player(SideId::P2, "P2".to_string(), vec![build_set("Pikachu")]);
        battle.start();
        for side in &mut battle.sides {
            side.set_active_slot(0, Some(0));
            let pokemon = &mut side.pokemon[0];
            pokemon.is_active = true;
            pokemon.maxhp = 100;
            pokemon.hp = 100;
            pokemon.stats.hp = 100;
        }
        battle
    }

    #[test]
    fn terminal_result_overrides_heuristic_score() {
        let mut battle = make_battle();
        battle.ended = true;
        battle.winner = Some(SideId::P1);

        assert_eq!(evaluate(&battle, 0), 1.0);
        assert_eq!(evaluate(&battle, 1), 0.0);
    }

    #[test]
    fn healthier_side_scores_above_half() {
        let mut battle = make_battle();
        battle.sides[1].pokemon[0].hp = 25;

        assert!(evaluate(&battle, 0) > 0.5);
        assert!(evaluate(&battle, 1) < 0.5);
    }

    #[test]
    fn status_penalty_affects_score() {
        let mut battle = make_battle();
        battle.sides[0].pokemon[0].status = StatusCondition::Par;

        assert!(evaluate(&battle, 0) < 0.5);
    }

    fn make_typed_battle(p1_species: &str, p2_species: &str) -> Battle {
        let mut battle = crate::battle::create_champions_battle(
            GameType::Singles,
            Some(PrngSeed::Gen5([1, 2, 3, 4])),
        );
        let data_dir =
            crate::data_loader::find_data_dir().expect("data directory not found");
        crate::data_loader::load_champions_data(&mut battle.dex, &data_dir);
        battle.set_player(SideId::P1, "P1".to_string(), vec![build_set(p1_species)]);
        battle.set_player(SideId::P2, "P2".to_string(), vec![build_set(p2_species)]);
        battle.start();
        for side in &mut battle.sides {
            side.set_active_slot(0, Some(0));
            let pokemon = &mut side.pokemon[0];
            pokemon.is_active = true;
            pokemon.maxhp = 100;
            pokemon.hp = 100;
            pokemon.stats.hp = 100;
        }
        battle
    }

    #[test]
    fn type_matchup_favors_offensive_advantage() {
        // Both at 100% HP. Vaporeon (Water) vs Charizard (Fire/Flying):
        // Water is super-effective on Fire AND Flying-isn't-relevant
        // since the type chart for Water vs Flying is neutral. So
        // best STAB matchup multiplier is 2.0 → +5 bonus on side 0.
        // The mirror calculation for Charizard sees Fire vs Water as
        // 0.5x → -3 penalty. P1's matchup score should be strictly
        // better than P2's.
        let battle = make_typed_battle("Vaporeon", "Charizard");
        let p1_score = evaluate(&battle, 0);
        let p2_score = evaluate(&battle, 1);
        assert!(
            p1_score > 0.5,
            "P1 (Vaporeon vs Charizard) should score above 0.5, got {p1_score}"
        );
        assert!(
            p2_score < 0.5,
            "P2 (Charizard vs Vaporeon) should score below 0.5, got {p2_score}"
        );
    }

    #[test]
    fn type_matchup_neutral_mirror_stays_at_half() {
        // Mirror Pikachu — both have neutral Electric STAB (Electric
        // is neutral on Electric). Score should be ~0.5.
        let battle = make_typed_battle("Pikachu", "Pikachu");
        let v = evaluate(&battle, 0);
        assert!(
            (v - 0.5).abs() < 0.05,
            "mirror Pikachu should evaluate near 0.5, got {v}"
        );
    }

    fn build_set_with(species: &str, item: &str, moves: &[&str]) -> PokemonSet {
        PokemonSet {
            name: species.to_string(),
            species: species.to_string(),
            ability: "Static".to_string(),
            item: item.to_string(),
            moves: moves.iter().map(|m| m.to_string()).collect(),
            level: 50,
            nature: Nature::Hardy,
            evs: StatsTable::default(),
            ivs: default_ivs(),
            ..Default::default()
        }
    }

    fn make_doubles_battle(p1: Vec<PokemonSet>, p2: Vec<PokemonSet>) -> Battle {
        let mut battle = crate::battle::create_champions_battle(
            GameType::Doubles,
            Some(PrngSeed::Gen5([1, 2, 3, 4])),
        );
        let data_dir =
            crate::data_loader::find_data_dir().expect("data directory not found");
        crate::data_loader::load_champions_data(&mut battle.dex, &data_dir);
        battle.set_player(SideId::P1, "P1".to_string(), p1);
        battle.set_player(SideId::P2, "P2".to_string(), p2);
        battle.start();
        // Promote slots 0 and 1 (the "leads" picked at TP). The
        // heuristic only inspects active slots + bench by Pokemon
        // index, so this mimics post-`apply_team_orders` shape.
        for side in &mut battle.sides {
            side.set_active_slot(0, Some(0));
            side.set_active_slot(1, Some(1));
            for slot_idx in [0usize, 1] {
                let pokemon = &mut side.pokemon[slot_idx];
                pokemon.is_active = true;
                pokemon.maxhp = 100;
                pokemon.hp = 100;
                pokemon.stats.hp = 100;
            }
        }
        battle
    }

    #[test]
    fn mega_charizard_x_reads_as_fire_dragon_for_matchup() {
        // Charizard @ Charizardite-X mega-evolves to Fire/Dragon. The
        // matchup helper must look that up via items.mega_stone, not
        // return the base Fire/Flying.
        let battle = make_doubles_battle(
            vec![
                build_set_with("Charizard", "Charizardite X", &["Flamethrower"]),
                build_set_with("Pikachu", "", &["Thunderbolt"]),
            ],
            vec![
                build_set_with("Pikachu", "", &["Thunderbolt"]),
                build_set_with("Pikachu", "", &["Thunderbolt"]),
            ],
        );
        let charizard = &battle.sides[0].pokemon[0];
        let mega = mega_forme_types_if_held(charizard, &battle.dex)
            .expect("Charizard with Charizardite-X must have a mega forme lookup");
        assert!(
            mega.contains(&PokemonType::Fire),
            "Mega Char-X is still Fire, got {:?}",
            mega
        );
        assert!(
            mega.contains(&PokemonType::Dragon),
            "Mega Char-X is Dragon (replacing Flying), got {:?}",
            mega
        );
        assert!(
            !mega.contains(&PokemonType::Flying),
            "Mega Char-X drops Flying, got {:?}",
            mega
        );
    }

    #[test]
    fn one_mega_per_side_only_first_lead_swaps_types() {
        // Both leads carry mega stones. The rule clause caps mega
        // evolution at one per side per battle, so the heuristic
        // must commit only the first slot to its mega forme. The
        // second lead's matchup types stay base form.
        let battle = make_doubles_battle(
            vec![
                build_set_with("Charizard", "Charizardite X", &["Flamethrower"]),
                build_set_with("Lopunny", "Lopunnite", &["High Jump Kick"]),
                build_set_with("Pikachu", "", &["Thunderbolt"]),
            ],
            vec![
                build_set_with("Pikachu", "", &["Thunderbolt"]),
                build_set_with("Pikachu", "", &["Thunderbolt"]),
            ],
        );
        let actives: Vec<&Pokemon> = vec![
            &battle.sides[0].pokemon[0],
            &battle.sides[0].pokemon[1],
        ];
        assert_eq!(
            pick_mega_slot(&actives, &battle.dex),
            Some(0),
            "first lead with a mega stone wins"
        );
        let types = matchup_types_for_actives(&actives, &battle.dex);
        assert_eq!(types.len(), 2);
        // Slot 0 = mega Char-X = Fire/Dragon
        assert!(
            types[0].contains(&PokemonType::Dragon),
            "slot 0 must read as mega forme (Fire/Dragon), got {:?}",
            types[0]
        );
        // Slot 1 = base Lopunny = Normal (NOT mega Lopunny which is
        // Normal/Fighting). The mega slot was already burned by Char.
        assert!(
            types[1].contains(&PokemonType::Normal),
            "slot 1 stays base form, got {:?}",
            types[1]
        );
        assert!(
            !types[1].contains(&PokemonType::Fighting),
            "slot 1 must NOT include the mega-Lopunny Fighting type, got {:?}",
            types[1]
        );
    }

    #[test]
    fn pick_mega_slot_returns_none_when_no_stones() {
        let battle = make_doubles_battle(
            vec![
                build_set_with("Pikachu", "", &["Thunderbolt"]),
                build_set_with("Pikachu", "", &["Thunderbolt"]),
            ],
            vec![
                build_set_with("Pikachu", "", &["Thunderbolt"]),
                build_set_with("Pikachu", "", &["Thunderbolt"]),
            ],
        );
        let actives: Vec<&Pokemon> = vec![
            &battle.sides[0].pokemon[0],
            &battle.sides[0].pokemon[1],
        ];
        assert!(pick_mega_slot(&actives, &battle.dex).is_none());
    }

    #[test]
    fn team_preview_eval_favors_offensive_type_advantage() {
        // P1 leads Garchomp + Heatran with Earthquake (4× SE on
        // Heatran which is Fire/Steel; Steel takes 2× from Ground,
        // Fire takes 2× from Ground → 4× total). P2 leads Heatran +
        // Charizard with status moves only. P1 has a clear offensive
        // matchup; sigmoid on the score difference must put P1
        // meaningfully above 0.5.
        let battle = make_doubles_battle(
            vec![
                build_set_with("Garchomp", "", &["Earthquake"]),
                build_set_with("Heatran", "", &["Flamethrower"]),
                build_set_with("Pikachu", "", &["Thunderbolt"]),
            ],
            vec![
                build_set_with("Heatran", "", &["Will-O-Wisp"]),
                build_set_with("Charizard", "", &["Will-O-Wisp"]),
                build_set_with("Pikachu", "", &["Thunderbolt"]),
            ],
        );
        let p1_score = evaluate_team_preview(&battle, 0);
        let p2_score = evaluate_team_preview(&battle, 1);
        assert!(
            p1_score > 0.55,
            "P1 with Earthquake into Fire/Steel + Fire/Flying leads should score >0.55, got {p1_score}"
        );
        assert!(
            p2_score < 0.45,
            "P2 (status-move-only into Garchomp) should score <0.45, got {p2_score}"
        );
    }

    #[test]
    fn team_preview_eval_mirror_stays_near_half() {
        // Same teams both sides → no offensive or defensive edge,
        // sigmoid output should be near 0.5.
        let team = || {
            vec![
                build_set_with("Pikachu", "", &["Thunderbolt"]),
                build_set_with("Pikachu", "", &["Thunderbolt"]),
            ]
        };
        let battle = make_doubles_battle(team(), team());
        let v = evaluate_team_preview(&battle, 0);
        assert!(
            (v - 0.5).abs() < 0.1,
            "mirror match should evaluate near 0.5, got {v}"
        );
    }
}

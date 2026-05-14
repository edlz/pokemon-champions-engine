//! Test-only battle factories and deterministic state snapshots for golden-diff tests.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::battle::{create_champions_battle, Battle};
use crate::data_loader::{find_data_dir, load_champions_data};
use crate::dex::Dex;
use crate::effect::{EffectState, EffectValue};
use crate::id::Id;
use crate::pokemon::{MoveSlot, PokemonHandle};
use crate::pokemon_set::PokemonSet;
use crate::prng::PrngSeed;
use crate::stats::{default_ivs, Nature, StatsTable};
use crate::types::{GameType, Gender, SideId, StatusCondition};

#[derive(Deserialize, Clone, Debug)]
pub struct TeamEntry {
    pub species: String,
    pub ability: String,
    #[serde(default)]
    pub item: String,
    pub moves: Vec<String>,
    #[serde(default = "default_nature")]
    pub nature: String,
    #[serde(default)]
    pub evs: EvSpread,
    #[serde(default)]
    pub gender: String,
    #[serde(default, alias = "teraType")]
    pub tera_type: Option<String>,
    #[serde(default, alias = "dynamaxLevel")]
    pub dynamax_level: Option<u8>,
    #[serde(default)]
    pub gigantamax: bool,
}

fn default_nature() -> String {
    "Serious".into()
}

#[derive(Deserialize, Default, Clone, Debug)]
pub struct EvSpread {
    #[serde(default)]
    pub hp: u16,
    #[serde(default)]
    pub atk: u16,
    #[serde(default)]
    pub def: u16,
    #[serde(default)]
    pub spa: u16,
    #[serde(default)]
    pub spd: u16,
    #[serde(default)]
    pub spe: u16,
}

#[derive(Serialize, Debug)]
pub struct Snapshot {
    pub label: String,
    pub turn: u32,
    pub ended: bool,
    pub winner: Option<String>,
    pub weather: String,
    pub terrain: String,
    pub pseudo_weather: BTreeMap<String, EffectStateSnapshot>,
    pub sides: Vec<SideSnapshot>,
}

#[derive(Serialize, Debug)]
pub struct SideSnapshot {
    pub stealth_rock: bool,
    pub spikes: u8,
    pub toxic_spikes: u8,
    pub sticky_web: bool,
    pub reflect: u8,
    pub light_screen: u8,
    pub tailwind: u8,
    pub side_conditions: BTreeMap<String, EffectStateSnapshot>,
    pub slot_conditions: Vec<BTreeMap<String, EffectStateSnapshot>>,
    pub pokemon: Vec<PokemonSnapshot>,
}

#[derive(Serialize, Debug)]
pub struct PokemonSnapshot {
    pub species: String,
    pub base_species: String,
    pub hp: u32,
    pub max_hp: u32,
    pub status: String,
    pub toxic_stage: u8,
    pub active: bool,
    pub fainted: bool,
    pub boosts: BoostSnapshot,
    pub item: String,
    pub ability: String,
    pub base_ability: String,
    pub last_item: String,
    pub last_move: String,
    pub types: Vec<String>,
    pub added_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terastallized: Option<String>,
    pub base_moves: Vec<String>,
    pub volatiles: BTreeMap<String, EffectStateSnapshot>,
    pub status_state: EffectStateSnapshot,
    pub item_state: EffectStateSnapshot,
    pub trapped: bool,
    pub maybe_trapped: bool,
    pub transformed: bool,
    pub newly_switched: bool,
    pub active_turn_started: u32,
}

#[derive(Serialize, Debug)]
pub struct BoostSnapshot {
    pub atk: i8,
    pub def: i8,
    pub spa: i8,
    pub spd: i8,
    pub spe: i8,
    pub accuracy: i8,
    pub evasion: i8,
}

#[derive(Serialize, Debug)]
pub struct EffectStateSnapshot {
    pub id: String,
    pub effect_order: u32,
    pub duration: Option<u32>,
    pub source_id: Option<String>,
    pub source_position: Option<usize>,
    pub data: BTreeMap<String, EffectValueSnapshot>,
}

#[derive(Serialize, Debug)]
#[serde(untagged)]
pub enum EffectValueSnapshot {
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
}

pub fn parse_nature(name: &str) -> Nature {
    match name.to_lowercase().as_str() {
        "adamant" => Nature::Adamant,
        "bashful" => Nature::Bashful,
        "bold" => Nature::Bold,
        "brave" => Nature::Brave,
        "calm" => Nature::Calm,
        "careful" => Nature::Careful,
        "docile" => Nature::Docile,
        "gentle" => Nature::Gentle,
        "hardy" => Nature::Hardy,
        "hasty" => Nature::Hasty,
        "impish" => Nature::Impish,
        "jolly" => Nature::Jolly,
        "lax" => Nature::Lax,
        "lonely" => Nature::Lonely,
        "mild" => Nature::Mild,
        "modest" => Nature::Modest,
        "naive" => Nature::Naive,
        "naughty" => Nature::Naughty,
        "quiet" => Nature::Quiet,
        "quirky" => Nature::Quirky,
        "rash" => Nature::Rash,
        "relaxed" => Nature::Relaxed,
        "sassy" => Nature::Sassy,
        "timid" => Nature::Timid,
        _ => Nature::Serious,
    }
}

fn effect_value_snapshot(value: &EffectValue) -> EffectValueSnapshot {
    match value {
        EffectValue::Bool(v) => EffectValueSnapshot::Bool(*v),
        EffectValue::Int(v) => EffectValueSnapshot::Int(*v),
        EffectValue::Float(v) => EffectValueSnapshot::Float(*v),
        EffectValue::Str(v) => EffectValueSnapshot::Str(v.clone()),
        EffectValue::Id(v) => EffectValueSnapshot::Str(v.as_str().to_string()),
    }
}

fn effect_state_snapshot(state: &EffectState) -> EffectStateSnapshot {
    EffectStateSnapshot {
        id: state.id.as_str().to_string(),
        effect_order: state.effect_order,
        duration: state.duration,
        source_id: state.source_id.as_ref().map(|id| id.as_str().to_string()),
        source_position: state.source_position,
        data: state
            .data
            .as_deref()
            .into_iter()
            .flat_map(|m| m.iter())
            .map(|(key, value)| (key.clone(), effect_value_snapshot(value)))
            .collect(),
    }
}

fn effect_map_snapshot(
    map: &rustc_hash::FxHashMap<Id, EffectState>,
) -> BTreeMap<String, EffectStateSnapshot> {
    map.iter()
        .map(|(id, state)| (id.as_str().to_string(), effect_state_snapshot(state)))
        .collect()
}

/// Build a [`PokemonSet`] from a [`TeamEntry`].
pub fn build_set(entry: &TeamEntry, dex: &Dex, level: u8) -> PokemonSet {
    let gender = match entry.gender.as_str() {
        "M" => Gender::Male,
        "F" => Gender::Female,
        "N" => fixed_or_single_species_gender(entry, dex)
            .unwrap_or_else(|| default_species_gender(entry, dex)),
        _ => default_species_gender(entry, dex),
    };

    PokemonSet {
        name: entry.species.clone(),
        species: entry.species.clone(),
        ability: entry.ability.clone(),
        item: entry.item.clone(),
        nature: parse_nature(&entry.nature),
        moves: entry.moves.clone(),
        evs: StatsTable {
            hp: entry.evs.hp,
            atk: entry.evs.atk,
            def: entry.evs.def,
            spa: entry.evs.spa,
            spd: entry.evs.spd,
            spe: entry.evs.spe,
        },
        ivs: StatsTable {
            hp: 31,
            atk: 31,
            def: 31,
            spa: 31,
            spd: 31,
            spe: 31,
        },
        level,
        gender,
        shiny: false,
        happiness: 255,
        hp_type: None,
        pokeball: None,
        gigantamax: entry.gigantamax,
        tera_type: entry.tera_type.clone(),
        dynamax_level: entry.dynamax_level,
    }
}

fn species_for_team_entry<'a>(
    entry: &TeamEntry,
    dex: &'a Dex,
) -> Option<&'a crate::dex::species::SpeciesData> {
    let species_id = Id::new(
        &entry
            .species
            .to_lowercase()
            .replace([' ', '-', '.', '\'', ':'], ""),
    );
    dex.get_species(&species_id)
}

fn fixed_or_single_species_gender(entry: &TeamEntry, dex: &Dex) -> Option<Gender> {
    let species = species_for_team_entry(entry, dex)?;
    if let Some(ref g) = species.gender {
        return match g.as_str() {
            "N" => Some(Gender::Genderless),
            "M" => Some(Gender::Male),
            "F" => Some(Gender::Female),
            _ => None,
        };
    }
    let ratio = species.gender_ratio.as_ref()?;
    if ratio.male == 0.0 && ratio.female > 0.0 {
        Some(Gender::Female)
    } else if ratio.female == 0.0 && ratio.male > 0.0 {
        Some(Gender::Male)
    } else if ratio.male == 0.0 && ratio.female == 0.0 {
        Some(Gender::Genderless)
    } else {
        None
    }
}

fn default_species_gender(entry: &TeamEntry, dex: &Dex) -> Gender {
    if let Some(gender) = fixed_or_single_species_gender(entry, dex) {
        return gender;
    }
    if let Some(species) = species_for_team_entry(entry, dex) {
        if let Some(ratio) = &species.gender_ratio {
            if ratio.male > 0.0 {
                return Gender::Male;
            }
            if ratio.female > 0.0 {
                return Gender::Female;
            }
        }
    }
    Gender::Male
}

pub fn snapshot_state(battle: &Battle) -> Snapshot {
    let winner = battle.winner.map(|w| match w {
        SideId::P1 => "P1".to_string(),
        SideId::P2 => "P2".to_string(),
        _ => format!("{}", w),
    });

    let weather_str = match battle.field.weather {
        crate::types::Weather::None => "none".to_string(),
        crate::types::Weather::RainDance => "raindance".to_string(),
        crate::types::Weather::SunnyDay => "sunnyday".to_string(),
        crate::types::Weather::Sandstorm => "sandstorm".to_string(),
        crate::types::Weather::Hail => "hail".to_string(),
        crate::types::Weather::Snow => "snowscape".to_string(),
        crate::types::Weather::PrimordialSea => "primordialsea".to_string(),
        crate::types::Weather::DesolateLand => "desolateland".to_string(),
        crate::types::Weather::DeltaStream => "deltastream".to_string(),
    };
    let terrain_str = match battle.field.terrain {
        crate::types::Terrain::None => "none".to_string(),
        crate::types::Terrain::ElectricTerrain => "electricterrain".to_string(),
        crate::types::Terrain::GrassyTerrain => "grassyterrain".to_string(),
        crate::types::Terrain::MistyTerrain => "mistyterrain".to_string(),
        crate::types::Terrain::PsychicTerrain => "psychicterrain".to_string(),
    };

    let sides = battle
        .sides
        .iter()
        .map(|side| {
            let active_indices: Vec<usize> = side.active.iter().filter_map(|idx| *idx).collect();
            let empty_active_slots = side.active.iter().filter(|idx| idx.is_none()).count();
            let mut active_fainted: Vec<(usize, u32)> = side
                .pokemon
                .iter()
                .enumerate()
                .filter(|(idx, p)| {
                    p.fainted
                        && p.hp == 0
                        && matches!(p.status, StatusCondition::None | StatusCondition::Fnt)
                        && active_indices.contains(idx)
                })
                .map(|(idx, p)| (idx, p.active_turn_started))
                .collect();
            let mut empty_slot_fainted: Vec<(usize, u32)> = side
                .pokemon
                .iter()
                .enumerate()
                .filter(|(idx, p)| {
                    p.fainted
                        && p.hp == 0
                        && matches!(p.status, StatusCondition::None | StatusCondition::Fnt)
                        && !active_indices.contains(idx)
                })
                .map(|(idx, p)| (idx, p.active_turn_started))
                .collect();
            empty_slot_fainted.sort_by(|(_, a_turn), (_, b_turn)| b_turn.cmp(a_turn));
            active_fainted.extend(empty_slot_fainted.into_iter().take(empty_active_slots));
            active_fainted.sort_by(|(_, a_turn), (_, b_turn)| b_turn.cmp(a_turn));
            let fnt_marker_indices: Vec<usize> =
                active_fainted.into_iter().map(|(idx, _)| idx).collect();
            SideSnapshot {
                stealth_rock: side.has_side_condition(&Id::new("stealthrock")),
                spikes: side
                    .get_side_condition(&Id::new("spikes"))
                    .and_then(|s| s.get_int("layers"))
                    .unwrap_or(0) as u8,
                toxic_spikes: side
                    .get_side_condition(&Id::new("toxicspikes"))
                    .and_then(|s| s.get_int("layers"))
                    .unwrap_or(0) as u8,
                sticky_web: side.has_side_condition(&Id::new("stickyweb")),
                reflect: side
                    .get_side_condition(&Id::new("reflect"))
                    .and_then(|s| s.duration)
                    .unwrap_or(0) as u8,
                light_screen: side
                    .get_side_condition(&Id::new("lightscreen"))
                    .and_then(|s| s.duration)
                    .unwrap_or(0) as u8,
                tailwind: side
                    .get_side_condition(&Id::new("tailwind"))
                    .and_then(|s| s.duration)
                    .unwrap_or(0) as u8,
                side_conditions: effect_map_snapshot(&side.side_conditions),
                slot_conditions: side
                    .slot_conditions
                    .iter()
                    .map(effect_map_snapshot)
                    .collect(),
                pokemon: side
                    .pokemon
                    .iter()
                    .enumerate()
                    .map(|(idx, p)| {
                        let snapshot_active =
                            active_indices.contains(&idx) && !p.fainted && p.hp > 0;
                        let species = p.species.name.clone();
                        let types = p.types.iter().map(|t| t.to_string()).collect();
                        let added_type = p.added_type.map(|t| t.to_string());

                        PokemonSnapshot {
                            species,
                            base_species: p.base_species.name.clone(),
                            hp: p.hp,
                            max_hp: p.maxhp,
                            status: if p.fainted
                                && matches!(p.status, StatusCondition::None | StatusCondition::Fnt)
                                && fnt_marker_indices.contains(&idx)
                            {
                                "fnt".into()
                            } else {
                                match p.status {
                                    StatusCondition::None => "none".into(),
                                    StatusCondition::Brn => "brn".into(),
                                    StatusCondition::Frz => "frz".into(),
                                    StatusCondition::Par => "par".into(),
                                    StatusCondition::Psn => "psn".into(),
                                    StatusCondition::Tox => "tox".into(),
                                    StatusCondition::Slp => "slp".into(),
                                    StatusCondition::Fnt => "none".into(),
                                }
                            },
                            toxic_stage: p.status_state.get_int("toxicCounter").unwrap_or(0) as u8,
                            active: snapshot_active,
                            fainted: p.fainted,
                            boosts: if p.fainted {
                                BoostSnapshot {
                                    atk: 0,
                                    def: 0,
                                    spa: 0,
                                    spd: 0,
                                    spe: 0,
                                    accuracy: 0,
                                    evasion: 0,
                                }
                            } else {
                                BoostSnapshot {
                                    atk: p.boosts.atk,
                                    def: p.boosts.def,
                                    spa: p.boosts.spa,
                                    spd: p.boosts.spd,
                                    spe: p.boosts.spe,
                                    accuracy: p.boosts.accuracy,
                                    evasion: p.boosts.evasion,
                                }
                            },
                            item: p.item.to_string(),
                            ability: p.ability.to_string(),
                            base_ability: p.base_ability.to_string(),
                            last_item: p.last_item.to_string(),
                            last_move: p
                                .last_move
                                .as_ref()
                                .map(|m| m.to_string())
                                .unwrap_or_default(),
                            types,
                            added_type,
                            // Fainted pokemon snapshot with no tera state, even if they
                            // tera'd before fainting. The internal field stays set but
                            // is never read on a fainted pokemon.
                            terastallized: if p.fainted {
                                None
                            } else {
                                p.terastallized.map(|t| t.to_string())
                            },
                            base_moves: p.base_moves.iter().map(|m| m.to_string()).collect(),
                            volatiles: effect_map_snapshot(&p.volatiles),
                            status_state: effect_state_snapshot(&p.status_state),
                            item_state: effect_state_snapshot(&p.item_state),
                            trapped: p.trapped,
                            maybe_trapped: p.maybe_trapped,
                            transformed: p.transformed,
                            newly_switched: p.newly_switched,
                            active_turn_started: p.active_turn_started,
                        }
                    })
                    .collect(),
            }
        })
        .collect();

    Snapshot {
        label: String::new(),
        turn: battle.turn,
        ended: battle.ended,
        winner,
        weather: weather_str,
        terrain: terrain_str,
        pseudo_weather: effect_map_snapshot(&battle.field.pseudo_weather),
        sides,
    }
}

/// Computes battle stats and seeds the active slot to roster index 0 on each side.
pub fn build_singles_battle(
    p1_team: Vec<PokemonSet>,
    p2_team: Vec<PokemonSet>,
    seed: u64,
) -> Battle {
    build_battle_with_game_type(GameType::Singles, p1_team, p2_team, seed)
}

/// Computes stats and seeds active slots 0/1 to roster indices 0/1 on each side.
pub fn build_doubles_battle(
    p1_team: Vec<PokemonSet>,
    p2_team: Vec<PokemonSet>,
    seed: u64,
) -> Battle {
    build_battle_with_game_type(GameType::Doubles, p1_team, p2_team, seed)
}

/// Stops at `RequestState::TeamPreview` with stats finalized; the caller fills
/// active slots via `apply_team_orders`.
pub fn build_doubles_team_preview_battle(
    p1_team: Vec<PokemonSet>,
    p2_team: Vec<PokemonSet>,
    seed: u64,
) -> Battle {
    build_team_preview_battle_with_game_type(GameType::Doubles, p1_team, p2_team, seed)
}

fn build_battle_with_game_type(
    game_type: GameType,
    p1_team: Vec<PokemonSet>,
    p2_team: Vec<PokemonSet>,
    seed: u64,
) -> Battle {
    let mut battle = build_battle_core(game_type, p1_team, p2_team, seed);
    finalize_battle_stats(&mut battle);
    battle
}

fn build_team_preview_battle_with_game_type(
    game_type: GameType,
    p1_team: Vec<PokemonSet>,
    p2_team: Vec<PokemonSet>,
    seed: u64,
) -> Battle {
    let mut battle = build_battle_core(game_type, p1_team, p2_team, seed);
    finalize_team_preview_stats(&mut battle);
    battle
}

fn build_battle_core(
    game_type: GameType,
    p1_team: Vec<PokemonSet>,
    p2_team: Vec<PokemonSet>,
    seed: u64,
) -> Battle {
    let seed_arr = [
        (seed & 0xffff) as u16,
        ((seed >> 16) & 0xffff) as u16,
        ((seed >> 32) & 0xffff) as u16,
        ((seed >> 48) & 0xffff) as u16,
    ];
    let mut battle = create_champions_battle(game_type, Some(PrngSeed::Gen5(seed_arr)));
    let data_dir = find_data_dir().expect("data directory not found");
    load_champions_data(&mut battle.dex, &data_dir);
    battle.set_player(SideId::P1, "P1".to_string(), p1_team);
    battle.set_player(SideId::P2, "P2".to_string(), p2_team);
    battle.start();
    battle
}

fn finalize_team_preview_stats(battle: &mut Battle) {
    finalize_pokemon_stats(battle, false);
}

fn finalize_battle_stats(battle: &mut Battle) {
    finalize_pokemon_stats(battle, true);
}

/// Normalizes level=50, swaps mega-forme entries back to base, recomputes stats and
/// move slots, and wires per-pokemon mega-evo eligibility. When `activate_leads` is
/// true, the first `active_slots` slots are promoted and marked active (in-battle
/// shape); otherwise active flags are cleared (team-preview shape).
fn finalize_pokemon_stats(battle: &mut Battle, activate_leads: bool) {
    use crate::stats::calc_all_stats;

    for side in &mut battle.sides {
        let active_count = side.active_slots.min(side.pokemon.len());
        if activate_leads {
            for slot in 0..active_count {
                side.set_active_slot(slot, Some(slot));
            }
        }
        for pokemon in &mut side.pokemon {
            pokemon.level = 50;
            pokemon.set.level = 50;

            // Mega-forme entries (e.g. "Gengar-Mega @ Gengarite") start as the base species
            // holding the stone; the mega becomes a per-turn MoveMega choice.
            let is_mega_forme = pokemon.species.is_mega
                || pokemon
                    .species
                    .forme
                    .as_deref()
                    .map(|f| f.starts_with("Mega"))
                    .unwrap_or(false);
            if is_mega_forme {
                let base_name = pokemon.species.base_species_name().to_string();
                let base_id = Id::new(&base_name);
                if let Some(base_species) = battle.dex.get_species(&base_id).cloned() {
                    pokemon.set.species = base_species.name.clone();
                    pokemon.species = base_species.clone();
                    pokemon.base_species = base_species;
                }
            }

            let stats = calc_all_stats(
                &pokemon.species.base_stats,
                &pokemon.set.evs,
                pokemon.set.nature,
                false,
            );
            pokemon.stats = stats;
            pokemon.maxhp = stats.hp as u32;
            pokemon.hp = stats.hp as u32;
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
            if !activate_leads {
                pokemon.is_active = false;
                pokemon.brought = false;
            }
        }
        if activate_leads {
            for slot in 0..active_count {
                side.pokemon[slot].is_active = true;
            }
        }
    }

    // Second pass: `battle_actions::can_mega_evo` takes `&Battle`, incompatible with the
    // `&mut side.pokemon` loop above.
    let side_count = battle.sides.len();
    for side_idx in 0..side_count {
        let pokemon_count = battle.sides[side_idx].pokemon.len();
        for pi in 0..pokemon_count {
            let mega = crate::battle_actions::can_mega_evo(battle, PokemonHandle::new(side_idx, pi));
            battle.sides[side_idx].pokemon[pi].can_mega_evo = mega;
        }
    }
}

/// Minimal 2-Pikachu mirror team for smoke tests.
pub fn default_pikachu_team() -> Vec<PokemonSet> {
    vec![
        pikachu_set(&["Thunderbolt", "Quick Attack"]),
        pikachu_set(&["Thunderbolt"]),
    ]
}

fn pikachu_set(moves: &[&str]) -> PokemonSet {
    PokemonSet {
        name: "Pikachu".to_string(),
        species: "Pikachu".to_string(),
        ability: "Static".to_string(),
        moves: moves.iter().map(|m| (*m).to_string()).collect(),
        level: 50,
        nature: Nature::Hardy,
        evs: StatsTable::default(),
        ivs: default_ivs(),
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn load_dex() -> Dex {
        let mut dex = Dex::new(9);
        let data_dir =
            crate::data_loader::find_data_dir().expect("data directory not found");
        crate::data_loader::load_champions_data(&mut dex, &data_dir);
        dex
    }

    fn team_entry(species: &str, gender: &str) -> TeamEntry {
        TeamEntry {
            species: species.to_string(),
            ability: "none".to_string(),
            item: String::new(),
            moves: vec!["tackle".to_string()],
            nature: "Serious".to_string(),
            evs: EvSpread::default(),
            gender: gender.to_string(),
            gigantamax: false,
            tera_type: None,
            dynamax_level: Some(10),
        }
    }

    #[test]
    fn replay_gender_n_defaults_variable_species_to_ps_gender() {
        let dex = load_dex();
        let set = build_set(&team_entry("Tyranitar", "N"), &dex, 50);
        assert_eq!(set.gender, Gender::Male);
    }

    #[test]
    fn replay_gender_n_uses_fixed_genderless_metadata_for_rotom() {
        let dex = load_dex();
        let rotom = build_set(&team_entry("Rotom", "N"), &dex, 50);
        let chandelure = build_set(&team_entry("Chandelure", "N"), &dex, 50);

        assert_eq!(rotom.gender, Gender::Genderless);
        assert_ne!(chandelure.gender, Gender::Genderless);
    }

    /// PS export entries declared as `*-Mega`, `*-Mega-X`, or `*-Mega-Y`
    /// must be normalized to the base species during battle setup. The
    /// vendored teams ship with these declarations, and
    /// `finalize_team_preview_stats` (and its in-battle sibling) handle
    /// the swap. This test pins that contract on a deliberately mixed
    /// team so a regression in the normalization path can't slip
    /// through unnoticed.
    #[test]
    fn team_preview_normalizes_mega_forme_declarations() {
        use crate::teams;

        let team_text = "\
Froslass-Mega @ Froslassite
Ability: Cursed Body
Level: 50
EVs: 252 HP / 4 SpA / 252 Spe
Timid Nature
- Ice Beam
- Shadow Ball
- Will-O-Wisp
- Protect

Charizard-Mega-Y @ Charizardite Y
Ability: Drought
Level: 50
EVs: 4 HP / 252 SpA / 252 Spe
Timid Nature
- Heat Wave
- Air Slash
- Solar Beam
- Protect

Garchomp @ Life Orb
Ability: Rough Skin
Level: 50
EVs: 0 HP / 252 Atk / 252 Spe
Jolly Nature
- Earthquake
- Rock Slide
- Protect
- Stomping Tantrum

Incineroar @ Sitrus Berry
Ability: Intimidate
Level: 50
EVs: 252 HP / 4 Atk / 252 SpD
Careful Nature
- Fake Out
- Knock Off
- Parting Shot
- Protect

Kingambit @ Black Glasses
Ability: Defiant
Level: 50
EVs: 252 HP / 252 Atk / 4 Def
Adamant Nature
- Kowtow Cleave
- Sucker Punch
- Iron Head
- Protect

Pelipper @ Focus Sash
Ability: Drizzle
Level: 50
EVs: 252 HP / 252 SpA / 4 SpD
Modest Nature
- Hurricane
- Hydro Pump
- Tailwind
- Protect
";
        let team = teams::import(team_text).expect("team should parse");
        assert_eq!(team.len(), 6, "expected 6-mon roster");
        assert_eq!(
            team[0].species, "Froslass-Mega",
            "PS-export species reaches the engine as the literal mega name"
        );
        assert_eq!(team[1].species, "Charizard-Mega-Y");

        let battle = build_doubles_team_preview_battle(team.clone(), team, 0);

        let p1_lead = &battle.sides[0].pokemon[0];
        assert_eq!(
            p1_lead.species.id,
            Id::new("froslass"),
            "Mega-suffix species should normalize to base"
        );
        let item_id = Id::new(&p1_lead.set.item);
        assert_eq!(
            item_id,
            Id::new("Froslassite"),
            "mega stone should remain held after normalization"
        );

        let p1_slot1 = &battle.sides[0].pokemon[1];
        assert_eq!(
            p1_slot1.species.id,
            Id::new("charizard"),
            "Mega-Y-suffix species should normalize to base"
        );
        let item_id = Id::new(&p1_slot1.set.item);
        assert_eq!(item_id, Id::new("Charizardite Y"));

        assert_eq!(battle.sides[0].pokemon[2].species.id, Id::new("garchomp"));
        assert_eq!(battle.sides[0].pokemon[3].species.id, Id::new("incineroar"));
    }
}

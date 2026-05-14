use super::*;

pub(crate) fn on_damaging_hit_boost(
    defender: &Pokemon,
    move_data: &crate::dex::moves::MoveData,
    move_type: PokemonType,
    _was_crit: bool,
    hp_before: u32,
    hp_after: u32,
) -> crate::stats::BoostsTable {
    let mut b = crate::stats::BoostsTable::default();
    let ability = defender.ability.as_str();
    let cat = move_data.category;

    match ability {
        "stamina" => {
            b.def = 1;
        }
        "weakarmor" => {
            if cat == Category::Physical {
                b.def = -1;
                b.spe = 2;
            }
        }
        "justified" => {
            if move_type == PokemonType::Dark {
                b.atk = 1;
            }
        }
        "rattled" => {
            if matches!(
                move_type,
                PokemonType::Dark | PokemonType::Bug | PokemonType::Ghost
            ) {
                b.spe = 1;
            }
        }
        "watercompaction" => {
            if move_type == PokemonType::Water {
                b.def = 2;
            }
        }
        "steamengine" => {
            if matches!(move_type, PokemonType::Water | PokemonType::Fire) {
                b.spe = 6;
            }
        }
        "angerpoint" => {}
        "berserk" => {
            // Fires only when this hit crosses the 50% threshold (above → at-or-below).
            let half = defender.maxhp / 2;
            if hp_before > half && hp_after <= half && hp_after > 0 {
                b.spa = 1;
            }
        }
        _ => {}
    }
    b
}

pub(crate) type SpreadWorkingBranch = (StateInstructions, bool);

pub(crate) struct SpreadHitContext {
    pub(crate) damage_modifier: (u64, u64),
    pub(crate) friend_guard_allies: Vec<PokemonHandle>,
    pub(crate) aura_state: SpreadAuraState,
}

pub(crate) fn source_consumed_gem_type_in_branch(
    branch: &StateInstructions,
    source: PokemonHandle,
) -> Option<PokemonType> {
    branch.instruction_list.iter().find_map(|inst| match inst {
        Instruction::SetItem {
            pokemon,
            old_item,
            new_item,
            ..
        } if *pokemon == source && new_item.is_empty() => gem_item_type(old_item.as_str()),
        _ => None,
    })
}

pub(crate) fn append_crash_damage_if_needed(
    battle: &Battle,
    source: PokemonHandle,
    move_id: &Id,
    branch: &mut StateInstructions,
) {
    if !matches!(
        move_id.as_str(),
        "highjumpkick" | "jumpkick" | "supercellslam" | "axekick"
    ) {
        return;
    }

    let src = battle.get_pokemon(source);
    if src.hp == 0 || src.fainted || src.ability.as_str() == "magicguard" {
        return;
    }

    let crash = (src.maxhp / 2).max(1).min(src.hp);
    branch.push(Instruction::Damage {
        pokemon: source,
        amount: crash,
    });
    if crash >= src.hp {
        branch.push(Instruction::faint(
            source,
            battle.sides[source.side].current_slot(source.index),
            src.boosts,
        ));
    }
}

pub(crate) fn append_self_destruct_damage_if_needed(
    battle: &Battle,
    source: PokemonHandle,
    move_data: &MoveData,
    branch: &mut StateInstructions,
) {
    if !matches!(
        move_data.selfdestruct,
        Some(crate::dex::moves::SelfDestruct::Always)
    ) {
        return;
    }
    let src = battle.get_pokemon(source);
    if src.hp == 0 || src.fainted {
        return;
    }
    branch.push(Instruction::Damage {
        pokemon: source,
        amount: src.hp,
    });
    branch.push(Instruction::faint(
        source,
        battle.sides[source.side].current_slot(source.index),
        src.boosts,
    ));
}

pub(crate) fn append_mind_blown_recoil_if_needed(
    battle: &Battle,
    source: PokemonHandle,
    move_data: &MoveData,
    branch: &mut StateInstructions,
) {
    if !move_data.mind_blown_recoil {
        return;
    }
    let src = battle.get_pokemon(source);
    if src.hp == 0 || src.fainted || src.ability.as_str() == "magicguard" {
        return;
    }
    let amount = src.maxhp.div_ceil(2).max(1);
    push_self_damage_instruction(battle, branch, source, amount);
}

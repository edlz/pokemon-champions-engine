//! Compact typed actions and `ActionKey` packing.

use serde::{Deserialize, Serialize};

use crate::engine::{ChoiceKind, SlotAction};
use crate::id::Id;
use crate::pokemon::Pokemon;
use crate::side::Side;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ActionKey(pub u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SinglesAction {
    Move { move_slot: u8 },
    Switch { roster_index: u8 },
    Pass,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct RelativeTarget(pub i8);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SlotActionSpec {
    Move {
        move_slot: u8,
        target: RelativeTarget,
    },
    Switch {
        roster_index: u8,
    },
    Pass,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct DoublesAction {
    pub left: SlotActionSpec,
    pub right: SlotActionSpec,
}

impl ActionKey {
    const KIND_MOVE: u32 = 0;
    const KIND_SWITCH: u32 = 1;
    const KIND_PASS: u32 = 2;

    pub fn singles(action: SinglesAction) -> Self {
        match action {
            SinglesAction::Move { move_slot } => Self(Self::KIND_MOVE << 24 | move_slot as u32),
            SinglesAction::Switch { roster_index } => {
                Self(Self::KIND_SWITCH << 24 | roster_index as u32)
            }
            SinglesAction::Pass => Self(Self::KIND_PASS << 24),
        }
    }

    pub fn slot(slot_index: u8, action: SlotActionSpec) -> Self {
        let encoded = encode_slot_action(action);
        Self((slot_index as u32) << 24 | encoded)
    }

    pub fn doubles(action: DoublesAction) -> Self {
        let left = encode_slot_action(action.left);
        let right = encode_slot_action(action.right);
        Self(0x8000_0000 | (left << 12) | right)
    }
}

fn encode_slot_action(action: SlotActionSpec) -> u32 {
    match action {
        SlotActionSpec::Move { move_slot, target } => {
            let target = (target.0 as i16 as u16 & 0xff) as u32;
            (ActionKey::KIND_MOVE << 10) | ((move_slot as u32) << 8) | target
        }
        SlotActionSpec::Switch { roster_index } => {
            (ActionKey::KIND_SWITCH << 10) | roster_index as u32
        }
        SlotActionSpec::Pass => ActionKey::KIND_PASS << 10,
    }
}

pub fn singles_action_from_choice_kind(
    active: &Pokemon,
    choice: &ChoiceKind,
) -> Option<SinglesAction> {
    match choice {
        ChoiceKind::Move { id, .. } => {
            move_slot_for_id(active, id).map(|move_slot| SinglesAction::Move { move_slot })
        }
        ChoiceKind::Switch(roster_index) => Some(SinglesAction::Switch {
            roster_index: (*roster_index).try_into().ok()?,
        }),
        ChoiceKind::Pass => Some(SinglesAction::Pass),
    }
}

pub fn singles_action_to_choice_kind(
    active: &Pokemon,
    action: SinglesAction,
) -> Option<ChoiceKind> {
    match action {
        SinglesAction::Move { move_slot } => move_id_for_slot(active, move_slot)
            .cloned()
            .map(ChoiceKind::move_simple),
        SinglesAction::Switch { roster_index } => Some(ChoiceKind::Switch(roster_index as usize)),
        SinglesAction::Pass => Some(ChoiceKind::Pass),
    }
}

pub fn slot_action_spec_from_slot_action(
    active: &Pokemon,
    action: &SlotAction,
) -> Option<SlotActionSpec> {
    match action {
        SlotAction::Move {
            move_id,
            target_loc,
            ..
        } => move_slot_for_id(active, move_id).map(|move_slot| SlotActionSpec::Move {
            move_slot,
            target: RelativeTarget(*target_loc),
        }),
        SlotAction::Switch(roster_index) => Some(SlotActionSpec::Switch {
            roster_index: (*roster_index).try_into().ok()?,
        }),
        SlotAction::Pass => Some(SlotActionSpec::Pass),
    }
}

pub fn slot_action_spec_to_slot_action(
    active: &Pokemon,
    action: SlotActionSpec,
) -> Option<SlotAction> {
    match action {
        SlotActionSpec::Move { move_slot, target } => move_id_for_slot(active, move_slot)
            .cloned()
            .map(|move_id| SlotAction::move_simple(move_id, target.0)),
        SlotActionSpec::Switch { roster_index } => Some(SlotAction::Switch(roster_index as usize)),
        SlotActionSpec::Pass => Some(SlotAction::Pass),
    }
}

pub fn parse_ps_singles_choice(input: &str) -> Option<SinglesAction> {
    let mut parts = input.split_whitespace();
    match parts.next()? {
        "move" => {
            let slot = parts.next()?.parse::<u8>().ok()?.checked_sub(1)?;
            Some(SinglesAction::Move { move_slot: slot })
        }
        "switch" => {
            let roster_index = parts.next()?.parse::<u8>().ok()?.checked_sub(1)?;
            Some(SinglesAction::Switch { roster_index })
        }
        "pass" => Some(SinglesAction::Pass),
        _ => None,
    }
}

pub fn parse_ps_slot_action(input: &str) -> Option<SlotActionSpec> {
    let mut parts = input.split_whitespace();
    match parts.next()? {
        "move" => {
            let move_slot = parts.next()?.parse::<u8>().ok()?.checked_sub(1)?;
            let target = parts
                .next()
                .and_then(|raw| raw.parse::<i8>().ok())
                .unwrap_or(0);
            Some(SlotActionSpec::Move {
                move_slot,
                target: RelativeTarget(target),
            })
        }
        "switch" => {
            let roster_index = parts.next()?.parse::<u8>().ok()?.checked_sub(1)?;
            Some(SlotActionSpec::Switch { roster_index })
        }
        "pass" => Some(SlotActionSpec::Pass),
        _ => None,
    }
}

pub fn format_ps_singles_choice(action: SinglesAction) -> String {
    match action {
        SinglesAction::Move { move_slot } => format!("move {}", move_slot + 1),
        SinglesAction::Switch { roster_index } => format!("switch {}", roster_index + 1),
        SinglesAction::Pass => "pass".to_string(),
    }
}

pub fn format_ps_slot_action(action: SlotActionSpec) -> String {
    match action {
        SlotActionSpec::Move { move_slot, target } => {
            if target.0 == 0 {
                format!("move {}", move_slot + 1)
            } else {
                format!("move {} {}", move_slot + 1, target.0)
            }
        }
        SlotActionSpec::Switch { roster_index } => format!("switch {}", roster_index + 1),
        SlotActionSpec::Pass => "pass".to_string(),
    }
}

pub fn format_singles_label(action: SinglesAction, active: &Pokemon, side: &Side) -> String {
    match action {
        SinglesAction::Move { move_slot } => {
            let name = move_name_for_slot(active, move_slot).unwrap_or("Unknown");
            format!("Move: {name}")
        }
        SinglesAction::Switch { roster_index } => {
            let name = pokemon_label(side, roster_index as usize);
            format!("Switch -> {name}")
        }
        SinglesAction::Pass => "Pass".to_string(),
    }
}

pub fn format_slot_label(action: SlotActionSpec, active: &Pokemon, side: &Side) -> String {
    match action {
        SlotActionSpec::Move { move_slot, target } => {
            let name = move_name_for_slot(active, move_slot).unwrap_or("Unknown");
            if target.0 == 0 {
                format!("Move: {name}")
            } else {
                format!("Move: {name} @ {}", target.0)
            }
        }
        SlotActionSpec::Switch { roster_index } => {
            let name = pokemon_label(side, roster_index as usize);
            format!("Switch -> {name}")
        }
        SlotActionSpec::Pass => "Pass".to_string(),
    }
}

pub(crate) fn move_slot_for_id(active: &Pokemon, move_id: &Id) -> Option<u8> {
    active
        .move_slots
        .iter()
        .position(|slot| slot.id == *move_id)
        .or_else(|| active.base_moves.iter().position(|id| id == move_id))
        .and_then(|slot| slot.try_into().ok())
}

fn move_id_for_slot(active: &Pokemon, move_slot: u8) -> Option<&Id> {
    active
        .move_slots
        .get(move_slot as usize)
        .map(|slot| &slot.id)
        .or_else(|| active.base_moves.get(move_slot as usize))
}

fn move_name_for_slot(active: &Pokemon, move_slot: u8) -> Option<&str> {
    active
        .move_slots
        .get(move_slot as usize)
        .map(|slot| slot.move_name.as_str())
        .or_else(|| {
            active
                .base_moves
                .get(move_slot as usize)
                .map(|id| id.as_str())
        })
}

fn pokemon_label(side: &Side, roster_index: usize) -> &str {
    side.pokemon
        .get(roster_index)
        .map(|pokemon| {
            if pokemon.set.name.is_empty() {
                pokemon.species.name.as_str()
            } else {
                pokemon.set.name.as_str()
            }
        })
        .unwrap_or("Unknown")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dex::species::SpeciesData;
    use crate::pokemon::{MoveSlot, Pokemon};
    use crate::pokemon_set::PokemonSet;
    use crate::types::SideId;

    fn test_species() -> SpeciesData {
        serde_json::from_value(serde_json::json!({
            "id": "pikachu",
            "name": "Pikachu",
            "num": 25,
            "types": ["Electric"],
            "baseStats": {"hp": 35, "atk": 55, "def": 40, "spa": 50, "spd": 50, "spe": 90},
            "abilities": {"0": "Static"}
        }))
        .unwrap()
    }

    fn test_pokemon() -> Pokemon {
        let mut set = PokemonSet::default();
        set.name = "Sparky".to_string();
        set.species = "Pikachu".to_string();
        set.moves = vec!["Thunderbolt".to_string(), "Protect".to_string()];
        let mut pokemon = Pokemon::new(set, test_species(), 0);
        pokemon.move_slots = pokemon
            .base_moves
            .iter()
            .map(|id| MoveSlot {
                id: id.clone(),
                move_index: None,
                move_name: id.as_str().to_string(),
                pp: 16,
                maxpp: 16,
                target: None,
                disabled: false,
                disabled_source: None,
                used: false,
            })
            .collect();
        pokemon
    }

    #[test]
    fn singles_choice_round_trip_uses_move_slot() {
        let pokemon = test_pokemon();
        let choice = ChoiceKind::move_simple(Id::new("Protect"));

        let action = singles_action_from_choice_kind(&pokemon, &choice).unwrap();

        assert_eq!(action, SinglesAction::Move { move_slot: 1 });
        assert!(matches!(
            singles_action_to_choice_kind(&pokemon, action),
            Some(ChoiceKind::Move { id, .. }) if id == Id::new("protect")
        ));
        assert_eq!(format_ps_singles_choice(action), "move 2");
    }

    #[test]
    fn slot_action_round_trip_preserves_target() {
        let pokemon = test_pokemon();
        let action = SlotAction::Move {
            move_id: Id::new("Thunderbolt"),
            target_loc: -1,
            mechanic: None,
        };

        let spec = slot_action_spec_from_slot_action(&pokemon, &action).unwrap();

        assert_eq!(
            spec,
            SlotActionSpec::Move {
                move_slot: 0,
                target: RelativeTarget(-1)
            }
        );
        assert!(matches!(
            slot_action_spec_to_slot_action(&pokemon, spec),
            Some(SlotAction::Move { move_id, target_loc, .. }) if move_id == Id::new("thunderbolt") && target_loc == -1
        ));
    }

    #[test]
    fn formats_labels_without_protocol_strings_in_keys() {
        let pokemon = test_pokemon();
        let side = Side::new(SideId::P1, "P1".to_string(), vec![pokemon.clone()], 1);
        let action = SinglesAction::Move { move_slot: 0 };

        assert_eq!(ActionKey::singles(action), ActionKey(0));
        assert_eq!(
            format_singles_label(action, &pokemon, &side),
            "Move: thunderbolt"
        );
    }
}

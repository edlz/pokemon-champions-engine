use crate::id::Id;
use crate::stats::{EvTable, IvTable, Nature, StatsTable};
use crate::types::Gender;

/// A single Pokemon as specified in a team sheet, prior to entering battle.
#[derive(Clone, Debug)]
pub struct PokemonSet {
    pub name: String,
    pub species: String,
    pub item: String,
    pub ability: String,
    pub moves: Vec<String>,
    pub nature: Nature,
    pub evs: EvTable,
    pub ivs: IvTable,
    pub level: u8,
    pub gender: Gender,
    pub shiny: bool,
    /// 0-255, affects Return / Frustration.
    pub happiness: u8,
    pub hp_type: Option<String>,
    pub pokeball: Option<String>,
    pub gigantamax: bool,
    pub tera_type: Option<String>,
    pub dynamax_level: Option<u8>,
}

impl Default for PokemonSet {
    fn default() -> Self {
        PokemonSet {
            name: String::new(),
            species: String::new(),
            item: String::new(),
            ability: String::new(),
            moves: Vec::new(),
            nature: Nature::default(),
            evs: StatsTable::default(),
            ivs: crate::stats::default_ivs(),
            level: 100,
            gender: Gender::Genderless,
            shiny: false,
            happiness: 255,
            hp_type: None,
            pokeball: None,
            gigantamax: false,
            tera_type: None,
            dynamax_level: None,
        }
    }
}

impl PokemonSet {
    pub fn species_id(&self) -> Id {
        Id::new(&self.species)
    }

    pub fn item_id(&self) -> Id {
        Id::new(&self.item)
    }

    pub fn ability_id(&self) -> Id {
        Id::new(&self.ability)
    }

    pub fn move_ids(&self) -> Vec<Id> {
        self.moves.iter().map(|m| Id::new(m)).collect()
    }
}

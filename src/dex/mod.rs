//! Data access layer (Dex).
//!
//! Cached access to species, moves, abilities, items, conditions, and the
//! type chart for the Gen 9 Champions format.

pub mod abilities;
pub mod conditions;
pub mod items;
pub mod moves;
pub mod species;
pub mod typechart;

use std::sync::Arc;

use rustc_hash::FxHashMap as HashMap;

use crate::id::Id;

use self::abilities::AbilityData;
use self::conditions::ConditionData;
use self::items::ItemData;
use self::moves::MoveData;
use self::species::{LearnsetData, SpeciesData};
use self::typechart::TypeChart;

/// Stable index into the Dex's move table.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MoveIndex(pub usize);

impl MoveIndex {
    pub fn as_usize(self) -> usize {
        self.0
    }
}

/// Central data access layer.
///
/// `Clone` is provided for the PyO3 wrapper: a process-global Dex is cloned
/// once per `Battle::from_state` FFI call.
#[derive(Clone)]
pub struct Dex {
    pub gen: u8,
    species: HashMap<Id, SpeciesData>,
    /// Moves are `Arc`-wrapped so hot paths can retain a `MoveData`
    /// across `&mut Battle` calls via a refcount bump.
    moves: Vec<Arc<MoveData>>,
    move_index_by_id: HashMap<Id, MoveIndex>,
    abilities: HashMap<Id, AbilityData>,
    items: HashMap<Id, ItemData>,
    conditions: HashMap<Id, ConditionData>,
    learnsets: HashMap<Id, LearnsetData>,
    pub type_chart: TypeChart,
}

impl Dex {
    pub fn new(gen: u8) -> Self {
        Dex {
            gen,
            species: HashMap::default(),
            moves: Vec::new(),
            move_index_by_id: HashMap::default(),
            abilities: HashMap::default(),
            items: HashMap::default(),
            conditions: HashMap::default(),
            learnsets: HashMap::default(),
            type_chart: TypeChart::gen9(),
        }
    }

    pub fn get_species(&self, id: &Id) -> Option<&SpeciesData> {
        self.species.get(id)
    }

    pub fn register_species(&mut self, data: SpeciesData) {
        self.species.insert(data.id.clone(), data);
    }

    pub fn all_species(&self) -> impl Iterator<Item = &SpeciesData> {
        self.species.values()
    }

    pub fn species_count(&self) -> usize {
        self.species.len()
    }

    pub fn get_move(&self, id: &Id) -> Option<&MoveData> {
        self.move_index(id)
            .and_then(|idx| self.get_move_by_index(idx))
    }

    pub fn move_index(&self, id: &Id) -> Option<MoveIndex> {
        self.move_index_by_id.get(id).copied()
    }

    pub fn get_move_by_index(&self, index: MoveIndex) -> Option<&MoveData> {
        self.moves.get(index.as_usize()).map(|arc| &**arc)
    }

    /// Refcount-bump alternative to `get_move(id).cloned()`. Use when
    /// the caller needs to own MoveData while also holding `&mut Battle`.
    pub fn get_move_arc(&self, id: &Id) -> Option<Arc<MoveData>> {
        let idx = self.move_index(id)?;
        self.moves.get(idx.as_usize()).cloned()
    }

    pub fn get_move_arc_by_index(&self, index: MoveIndex) -> Option<Arc<MoveData>> {
        self.moves.get(index.as_usize()).cloned()
    }

    pub fn register_move(&mut self, data: MoveData) {
        if let Some(index) = self.move_index(&data.id) {
            self.moves[index.as_usize()] = Arc::new(data);
            return;
        }

        let index = MoveIndex(self.moves.len());
        self.move_index_by_id.insert(data.id.clone(), index);
        self.moves.push(Arc::new(data));
    }

    pub fn all_moves(&self) -> impl Iterator<Item = &MoveData> {
        self.moves.iter().map(|arc| &**arc)
    }

    /// Mutable reference for data-loading updates. Uses `Arc::make_mut`
    /// so any outstanding `Arc<MoveData>` clone retains its snapshot.
    pub fn get_move_mut(&mut self, id: &Id) -> Option<&mut MoveData> {
        let index = self.move_index(id)?;
        self.get_move_mut_by_index(index)
    }

    pub fn get_move_mut_by_index(&mut self, index: MoveIndex) -> Option<&mut MoveData> {
        let slot = self.moves.get_mut(index.as_usize())?;
        Some(Arc::make_mut(slot))
    }

    pub fn move_count(&self) -> usize {
        self.moves.len()
    }

    pub fn get_ability(&self, id: &Id) -> Option<&AbilityData> {
        self.abilities.get(id)
    }

    pub fn register_ability(&mut self, data: AbilityData) {
        self.abilities.insert(data.id.clone(), data);
    }

    pub fn all_abilities(&self) -> impl Iterator<Item = &AbilityData> {
        self.abilities.values()
    }

    pub fn get_item(&self, id: &Id) -> Option<&ItemData> {
        self.items.get(id)
    }

    pub fn register_item(&mut self, data: ItemData) {
        self.items.insert(data.id.clone(), data);
    }

    pub fn all_items(&self) -> impl Iterator<Item = &ItemData> {
        self.items.values()
    }

    pub fn get_learnset(&self, id: &Id) -> Option<&LearnsetData> {
        self.learnsets.get(id)
    }

    pub fn register_learnset(&mut self, species_id: Id, data: LearnsetData) {
        self.learnsets.insert(species_id, data);
    }

    pub fn get_condition(&self, id: &Id) -> Option<&ConditionData> {
        self.conditions.get(id)
    }

    pub fn register_condition(&mut self, data: ConditionData) {
        self.conditions.insert(data.id.clone(), data);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn move_data(id: &str, name: &str, pp: u32) -> MoveData {
        serde_json::from_value(serde_json::json!({
            "id": id,
            "name": name,
            "num": 1,
            "basePower": 40,
            "accuracy": 100,
            "pp": pp,
            "category": "Physical",
            "type": "Normal"
        }))
        .unwrap()
    }

    #[test]
    fn move_index_and_id_lookup_return_same_move() {
        let mut dex = Dex::new(9);
        dex.register_move(move_data("tackle", "Tackle", 35));

        let index = dex.move_index(&Id::new("tackle")).expect("move index");
        let by_id = dex.get_move(&Id::new("tackle")).expect("move by id");
        let by_index = dex.get_move_by_index(index).expect("move by index");

        assert_eq!(by_id.id, by_index.id);
        assert_eq!(by_id.name, "Tackle");
        assert_eq!(index.as_usize(), 0);
    }

    #[test]
    fn re_registering_move_keeps_stable_index() {
        let mut dex = Dex::new(9);
        dex.register_move(move_data("tackle", "Tackle", 35));
        let index = dex.move_index(&Id::new("tackle")).expect("move index");

        dex.register_move(move_data("tackle", "Tackle+", 20));

        assert_eq!(dex.move_index(&Id::new("tackle")), Some(index));
        assert_eq!(dex.move_count(), 1);
        assert_eq!(dex.get_move_by_index(index).unwrap().name, "Tackle+");
        assert_eq!(dex.get_move(&Id::new("tackle")).unwrap().pp, 20);
    }
}

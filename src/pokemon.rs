use rustc_hash::FxHashMap;

use crate::dex::moves::MoveData;
use crate::dex::species::SpeciesData;
use crate::dex::{Dex, MoveIndex};
use crate::effect::EffectState;
use crate::id::Id;
use crate::pokemon_set::PokemonSet;
use crate::stats::{BoostsTable, StatName, StatsTable};
use crate::types::{Gender, PokemonType, PokemonTypes, StatusCondition};

/// Stable, copyable identifier for a Pokemon. Used in place of `&Pokemon` so
/// callbacks can hold a reference across mutations of `Battle`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PokemonHandle {
    pub side: usize,
    pub index: usize,
}

impl PokemonHandle {
    pub fn new(side: usize, index: usize) -> Self {
        PokemonHandle { side, index }
    }

    pub fn side_id(&self, battle: &crate::battle::Battle) -> Id {
        Id::new(&format!("{}", battle.sides[self.side].id))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MoveSlot {
    pub id: Id,
    pub move_index: Option<MoveIndex>,
    pub move_name: String,
    pub pp: u32,
    pub maxpp: u32,
    pub target: Option<String>,
    pub disabled: bool,
    pub disabled_source: Option<String>,
    pub used: bool,
}

#[derive(Clone, Debug)]
pub struct Pokemon {
    pub set: PokemonSet,
    /// May change via Mega Evolution / forme change.
    pub species: SpeciesData,
    /// Revert target on switch-out.
    pub base_species: SpeciesData,
    pub position: usize,
    /// Protocol fullname, e.g. "p1a: Pikachu".
    pub fullname: String,
    /// Protocol details string, e.g. "Pikachu, L50, M".
    pub details: String,

    pub hp: u32,
    pub maxhp: u32,
    pub stats: StatsTable,
    pub level: u8,
    pub gender: Gender,

    pub status: StatusCondition,
    pub status_state: EffectState,

    pub boosts: BoostsTable,

    /// May differ from species types due to abilities/moves.
    pub types: PokemonTypes,
    /// Added type from Forest's Curse / Trick-or-Treat.
    pub added_type: Option<PokemonType>,

    pub move_slots: Vec<MoveSlot>,
    /// Pre-Transform move IDs.
    pub base_moves: Vec<Id>,
    pub last_move: Option<Id>,
    /// Target loc of the last move used, replayed by Instruct / Dancer.
    pub last_move_target_loc: Option<i8>,
    /// `true` = used, `false` = failed.
    pub move_this_turn_result: Option<bool>,
    /// Read by Stomping Tantrum / Temper Flare.
    pub move_last_turn_result: Option<bool>,

    pub ability: Id,
    pub base_ability: Id,

    pub item: Id,
    /// For Recycle / Harvest / Symbiosis.
    pub last_item: Id,
    pub item_state: EffectState,

    pub volatiles: FxHashMap<Id, EffectState>,

    pub fainted: bool,
    pub fainted_this_turn: bool,
    /// Set when a move action resolves; cleared at turn start. Force-switch enumeration
    /// uses this to gate the alive slot to `Pass` only when the occupant already moved.
    pub moved_this_turn: bool,
    /// Set when hp drops to 0 in `damage()`; cleared after AfterFaint dispatch.
    pub faint_pending: bool,
    pub active_turn_started: u32,
    pub active_move_actions: u32,
    pub trapped: bool,
    /// Partial trapping: might be trapped, so the choice can't be cancelled.
    pub maybe_trapped: bool,
    pub transformed: bool,
    pub is_active: bool,
    pub is_started: bool,
    pub speed: u32,
    pub newly_switched: bool,
    /// Used for Assurance, Emergency Exit, Wimp Out.
    pub hurt_this_turn: u32,
    /// Mirror Coat.
    pub special_damage_this_turn: u32,
    /// Counter.
    pub physical_damage_this_turn: u32,
    pub last_special_attacker: Option<PokemonHandle>,
    pub last_physical_attacker: Option<PokemonHandle>,
    pub last_damage: u32,
    /// Pokemon that damaged this one this turn (Avalanche, Revenge). Cleared each turn.
    pub hurt_by_this_turn: Vec<PokemonHandle>,
    pub times_attacked: u32,
    pub stats_raised_this_turn: bool,
    pub stats_lowered_this_turn: bool,
    pub intrepid_sword_boosted: bool,
    pub dauntless_shield_boosted: bool,
    /// Weight in hectograms.
    pub weighthg: u32,

    pub terastallized: Option<PokemonType>,
    /// `None` if this pokemon cannot terastallize.
    pub can_terastallize: Option<PokemonType>,
    pub stellar_boosted_types: PokemonTypes,

    pub can_mega_evo: Option<String>,

    pub illusion: Option<Box<IllusionData>>,

    pub hp_type: PokemonType,
    pub hp_power: u32,

    pub forme_regression: bool,

    /// Whether this pokemon was selected during team preview. Bring-N formats (Champions
    /// singles bring-3, doubles bring-4) commit a subset of the 6-pokemon roster; unbrought
    /// pokemon stay in `side.pokemon` for ID stability but are skipped by switch enumeration.
    /// Defaults to `true` so battles built without an explicit team-preview commit bring
    /// the entire roster.
    pub brought: bool,
}

#[derive(Clone, Debug)]
pub struct IllusionData {
    pub species: SpeciesData,
    pub gender: Gender,
    pub name: String,
}

impl Pokemon {
    pub fn new(set: PokemonSet, species: SpeciesData, position: usize) -> Self {
        let base_species = species.clone();
        let types: PokemonTypes = species.types.iter().copied().collect();
        let gender = set.gender;
        let level = set.level;
        let ability = set.ability_id();
        let item = set.item_id();
        let base_moves: Vec<Id> = set.move_ids();
        let move_slots = Vec::new();
        let weighthg = if species.weighthg > 0.0 {
            species.weighthg as u32
        } else {
            (species.weightkg * 10.0) as u32
        };

        Pokemon {
            set,
            species,
            base_species,
            position,
            fullname: String::new(),
            details: String::new(),
            hp: 0,
            maxhp: 0,
            stats: StatsTable::default(),
            level,
            gender,
            status: StatusCondition::None,
            status_state: EffectState::default(),
            boosts: BoostsTable::default(),
            types,
            added_type: None,
            move_slots,
            base_moves,
            last_move: None,
            last_move_target_loc: None,
            move_this_turn_result: None,
            move_last_turn_result: None,
            ability: ability.clone(),
            base_ability: ability,
            item,
            last_item: Id::none(),
            item_state: EffectState::default(),
            volatiles: FxHashMap::default(),
            fainted: false,
            fainted_this_turn: false,
            moved_this_turn: false,
            faint_pending: false,
            active_turn_started: 0,
            active_move_actions: 0,
            trapped: false,
            maybe_trapped: false,
            transformed: false,
            is_active: false,
            is_started: false,
            speed: 0,
            newly_switched: false,
            hurt_this_turn: 0,
            special_damage_this_turn: 0,
            physical_damage_this_turn: 0,
            last_special_attacker: None,
            last_physical_attacker: None,
            last_damage: 0,
            hurt_by_this_turn: Vec::new(),
            times_attacked: 0,
            stats_raised_this_turn: false,
            stats_lowered_this_turn: false,
            intrepid_sword_boosted: false,
            dauntless_shield_boosted: false,
            weighthg,
            terastallized: None,
            can_terastallize: None,
            stellar_boosted_types: PokemonTypes::new(),
            can_mega_evo: None,
            illusion: None,
            hp_type: PokemonType::Dark,
            hp_power: 60,
            forme_regression: false,
            brought: true,
        }
    }

    pub fn full_hp(&self) -> bool {
        self.hp == self.maxhp
    }

    /// HP as a percentage (0-100).
    pub fn hp_percent(&self) -> f64 {
        if self.maxhp == 0 {
            return 0.0;
        }
        self.hp as f64 * 100.0 / self.maxhp as f64
    }

    /// Returns actual damage dealt.
    pub fn damage(&mut self, amount: u32) -> u32 {
        let actual = amount.min(self.hp);
        self.hp -= actual;
        if self.hp == 0 && !self.fainted {
            self.fainted = true;
            self.fainted_this_turn = true;
            self.faint_pending = true;
            self.is_active = false;
            // Preserve last status on faint (don't overwrite to Fnt).
            self.boosts = crate::stats::BoostsTable::default();
        }
        actual
    }

    /// Returns actual HP restored.
    pub fn heal(&mut self, amount: u32) -> u32 {
        if self.fainted {
            return 0;
        }
        let actual = amount.min(self.maxhp - self.hp);
        self.hp += actual;
        actual
    }

    pub fn get_types(&self) -> &[PokemonType] {
        &self.types
    }

    /// Types after accounting for volatiles that strip/modify the type list.
    pub fn get_effective_types(&self) -> PokemonTypes {
        // Skip the Id::new("roost") allocation and Vec clone when Roost isn't held.
        let has_roost = self.terastallized.is_none() && !self.volatiles.is_empty() && {
            use std::sync::LazyLock;
            static ROOST_ID: LazyLock<crate::id::Id> =
                LazyLock::new(|| crate::id::Id::new("roost"));
            self.volatiles.contains_key(&*ROOST_ID)
        };
        let mut out: PokemonTypes = self.types.clone();
        if has_roost {
            out.retain(|t| *t != PokemonType::Flying);
            if out.is_empty() {
                // Pure Flying becomes Normal under Roost.
                out.push(PokemonType::Normal);
            }
        }
        out
    }

    /// Allocation-free variant of `get_effective_types`; unused slots are `None`.
    pub fn effective_types_inline(&self) -> [Option<PokemonType>; 3] {
        let mut out: [Option<PokemonType>; 3] = [None; 3];
        let has_roost = self.terastallized.is_none() && !self.volatiles.is_empty() && {
            use std::sync::LazyLock;
            static ROOST_ID: LazyLock<crate::id::Id> =
                LazyLock::new(|| crate::id::Id::new("roost"));
            self.volatiles.contains_key(&*ROOST_ID)
        };
        let mut n = 0;
        for &t in &self.types {
            if has_roost && t == PokemonType::Flying {
                continue;
            }
            if n < 3 {
                out[n] = Some(t);
                n += 1;
            }
        }
        if n == 0 && has_roost {
            out[0] = Some(PokemonType::Normal);
        }
        out
    }

    pub fn has_effective_type(&self, t: PokemonType) -> bool {
        self.effective_types_inline().contains(&Some(t))
    }

    pub fn effective_types(&self) -> PokemonTypes {
        self.get_effective_types()
    }

    /// Respects type-stripping volatiles (Roost, Burn Up, Double Shock) and the tera override,
    /// so e.g. STAB checks see Arcanine as typeless after Burn Up.
    pub fn has_type(&self, t: PokemonType) -> bool {
        self.get_effective_types().contains(&t) || self.added_type == Some(t)
    }

    /// Returns true if any stat changed.
    pub fn boost_by(&mut self, boosts: &BoostsTable) -> bool {
        self.boosts.boost_by(boosts)
    }

    pub fn clear_boosts(&mut self) {
        self.boosts = BoostsTable::default();
    }

    pub fn get_stat(&self, stat: StatName, unboosted: bool) -> u32 {
        let base = self.stats.get(stat) as u32;
        if unboosted || stat == StatName::Hp {
            return base;
        }
        let boost = match stat {
            StatName::Atk => self.boosts.atk,
            StatName::Def => self.boosts.def,
            StatName::SpA => self.boosts.spa,
            StatName::SpD => self.boosts.spd,
            StatName::Spe => self.boosts.spe,
            StatName::Hp => return base,
        };
        let (num, den) = BoostsTable::stat_multiplier(boost, false);
        base * num / den
    }

    pub fn update_speed(&mut self) {
        self.speed = self.get_action_speed(false);
    }

    /// Returns false if already present.
    pub fn add_volatile(&mut self, id: Id) -> bool {
        if self.volatiles.contains_key(&id) {
            return false;
        }
        self.volatiles.insert(id.clone(), EffectState::new(id));
        true
    }

    /// Returns true if it was present.
    pub fn remove_volatile(&mut self, id: &Id) -> bool {
        self.volatiles.remove(id).is_some()
    }

    #[inline]
    pub fn has_volatile(&self, id: &Id) -> bool {
        // Empty-map fast path: volatiles are absent on most pokemon turns.
        !self.volatiles.is_empty() && self.volatiles.contains_key(id)
    }

    #[inline]
    pub fn get_volatile(&self, id: &Id) -> Option<&EffectState> {
        if self.volatiles.is_empty() {
            return None;
        }
        self.volatiles.get(id)
    }

    /// Also wipes `last_move` / `last_move_target_loc` so Encore, Instruct, Dancer etc.
    /// cannot latch onto a move the previous occupant used before it switched out.
    pub fn clear_volatiles(&mut self) {
        self.volatiles.clear();
        self.last_move = None;
        self.last_move_target_loc = None;
    }

    pub fn has_ability(&self, id: &Id) -> bool {
        self.ability == *id
    }

    pub fn has_item(&self, id: &Id) -> bool {
        self.item == *id
    }

    /// Returns true if changed.
    pub fn set_ability(&mut self, id: Id) -> bool {
        if self.ability == id {
            return false;
        }
        self.ability = id;
        true
    }

    /// Returns the old item ID.
    pub fn set_item(&mut self, id: Id) -> Id {
        let old = std::mem::replace(&mut self.item, id);
        if !old.is_empty() {
            self.last_item = old.clone();
        }
        old
    }

    /// Returns the old item ID.
    pub fn take_item(&mut self) -> Id {
        self.set_item(Id::none())
    }

    /// Returns the old status if cured, or None if there was nothing to cure.
    /// Callers are responsible for emitting the protocol message using the returned status.
    pub fn cure_status(&mut self) -> Option<StatusCondition> {
        if self.status.is_none() {
            return None;
        }
        let old_status = self.status;
        self.status = StatusCondition::None;
        self.status_state = EffectState::default();
        Some(old_status)
    }

    pub fn init_move_slots(&mut self, moves: &[MoveData], calculate_pp: fn(&MoveData, u8) -> u32) {
        self.move_slots = moves
            .iter()
            .map(|m| {
                let pp_ups = if m.no_pp_boosts { 0 } else { 3 };
                let pp = calculate_pp(m, pp_ups);
                MoveSlot {
                    id: m.id.clone(),
                    move_index: None,
                    move_name: m.name.clone(),
                    pp,
                    maxpp: pp,
                    target: None,
                    disabled: false,
                    disabled_source: None,
                    used: false,
                }
            })
            .collect();
    }

    pub fn resolve_move_slot_indices(&mut self, dex: &Dex) {
        for slot in &mut self.move_slots {
            slot.move_index = dex.move_index(&slot.id);
        }
    }

    /// Returns the actual PP deducted.
    pub fn deduct_pp(&mut self, move_id: &Id, amount: u32) -> u32 {
        for slot in &mut self.move_slots {
            if slot.id == *move_id {
                slot.used = true;
                let actual = amount.min(slot.pp);
                slot.pp -= actual;
                return actual;
            }
        }
        0
    }

    /// Trick Room inverts as `10000 - speed`. Result is truncated to 13 bits.
    pub fn get_action_speed(&self, trick_room: bool) -> u32 {
        let mut speed = self.get_stat(StatName::Spe, false);
        if trick_room {
            speed = 10000_u32.saturating_sub(speed);
        }
        speed & 0x1FFF
    }
}

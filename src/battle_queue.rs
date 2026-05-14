use crate::id::Id;
use crate::pokemon::PokemonHandle;

pub const ORDER_TEAM: u32 = 1;
pub const ORDER_START: u32 = 2;
pub const ORDER_INSTASWITCH: u32 = 3;
pub const ORDER_BEFORE_TURN: u32 = 4;
pub const ORDER_BEFORE_TURN_MOVE: u32 = 5;
pub const ORDER_REVIVAL_BLESSING: u32 = 6;
pub const ORDER_RUN_SWITCH: u32 = 101;
pub const ORDER_SWITCH: u32 = 103;
pub const ORDER_MEGA_EVO: u32 = 104;
pub const ORDER_RUN_DYNAMAX: u32 = 105;
pub const ORDER_TERASTALLIZE: u32 = 106;
pub const ORDER_PRIORITY_CHARGE_MOVE: u32 = 107;
pub const ORDER_MOVE: u32 = 200;
pub const ORDER_RESIDUAL: u32 = 300;

#[derive(Clone, Debug)]
pub struct MoveAction {
    pub order: u32,
    pub priority: i8,
    pub fractional_priority: f32,
    pub speed: u32,
    pub pokemon: PokemonHandle,
    pub target_loc: i8,
    pub original_target: PokemonHandle,
    pub move_id: Id,
    pub mega: MegaState,
    pub zmove: Option<String>,
    pub max_move: Option<String>,
    pub source_effect: Option<Id>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MegaState {
    None,
    Pending,
    Done,
}

#[derive(Clone, Debug)]
pub struct SwitchAction {
    pub order: u32,
    pub priority: i8,
    pub speed: u32,
    pub pokemon: PokemonHandle,
    pub target: PokemonHandle,
    pub source_effect: Option<Id>,
}

#[derive(Clone, Debug)]
pub struct TeamAction {
    pub priority: i8,
    pub speed: u32,
    pub pokemon: PokemonHandle,
    pub index: usize,
}

#[derive(Clone, Debug)]
pub struct FieldAction {
    pub choice: FieldActionType,
    pub priority: i8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldActionType {
    Start,
    Residual,
    Pass,
    BeforeTurn,
}

#[derive(Clone, Debug)]
pub struct PokemonAction {
    pub choice: PokemonActionType,
    pub priority: i8,
    pub speed: u32,
    pub pokemon: PokemonHandle,
    pub event: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PokemonActionType {
    MegaEvo,
    MegaEvoX,
    MegaEvoY,
    Shift,
    RunSwitch,
    Event,
    RunDynamax,
    Terastallize,
}

#[derive(Clone, Debug)]
pub enum Action {
    Move(MoveAction),
    Switch(SwitchAction),
    Team(TeamAction),
    Field(FieldAction),
    Pokemon(PokemonAction),
}

impl Action {
    pub fn order(&self) -> u32 {
        match self {
            Action::Move(a) => a.order,
            Action::Switch(a) => a.order,
            Action::Team(_) => 1,
            Action::Field(a) => match a.choice {
                FieldActionType::Start => 2,
                FieldActionType::BeforeTurn => 4,
                FieldActionType::Residual => 300,
                FieldActionType::Pass => 200,
            },
            Action::Pokemon(a) => match a.choice {
                PokemonActionType::RunSwitch => 101,
                PokemonActionType::MegaEvo
                | PokemonActionType::MegaEvoX
                | PokemonActionType::MegaEvoY => 104,
                PokemonActionType::RunDynamax => 105,
                PokemonActionType::Terastallize => 106,
                PokemonActionType::Shift => 200,
                PokemonActionType::Event => 200,
            },
        }
    }

    pub fn priority(&self) -> i8 {
        match self {
            Action::Move(a) => a.priority,
            Action::Switch(a) => a.priority,
            Action::Team(a) => a.priority,
            Action::Field(a) => a.priority,
            Action::Pokemon(a) => a.priority,
        }
    }

    pub fn speed(&self) -> u32 {
        match self {
            Action::Move(a) => a.speed,
            Action::Switch(a) => a.speed,
            Action::Team(a) => a.speed,
            Action::Field(_) => 1,
            Action::Pokemon(a) => a.speed,
        }
    }

    pub fn fractional_priority(&self) -> f32 {
        match self {
            Action::Move(a) => a.fractional_priority,
            _ => 0.0,
        }
    }

    pub fn pokemon(&self) -> Option<PokemonHandle> {
        match self {
            Action::Move(a) => Some(a.pokemon),
            Action::Switch(a) => Some(a.pokemon),
            Action::Team(a) => Some(a.pokemon),
            Action::Field(_) => None,
            Action::Pokemon(a) => Some(a.pokemon),
        }
    }
}

/// Order ASC, priority DESC, fractional_priority DESC, speed DESC.
fn compare_priority(a: &Action, b: &Action) -> std::cmp::Ordering {
    let ord = a.order().cmp(&b.order());
    if ord != std::cmp::Ordering::Equal {
        return ord;
    }
    let pri = b.priority().cmp(&a.priority());
    if pri != std::cmp::Ordering::Equal {
        return pri;
    }
    let fp = b.fractional_priority().total_cmp(&a.fractional_priority());
    if fp != std::cmp::Ordering::Equal {
        return fp;
    }
    b.speed().cmp(&a.speed())
}

/// Sort order: order ASC, priority DESC, fractional priority DESC, speed DESC, random tiebreak.
pub struct BattleQueue {
    pub list: Vec<Action>,
}

impl BattleQueue {
    pub fn new() -> Self {
        BattleQueue { list: Vec::new() }
    }

    pub fn shift(&mut self) -> Option<Action> {
        if self.list.is_empty() {
            None
        } else {
            Some(self.list.remove(0))
        }
    }

    pub fn peek(&self) -> Option<&Action> {
        self.list.first()
    }

    pub fn push(&mut self, action: Action) {
        self.list.push(action);
    }

    pub fn unshift(&mut self, action: Action) {
        self.list.insert(0, action);
    }

    pub fn clear(&mut self) {
        self.list.clear();
    }

    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    pub fn len(&self) -> usize {
        self.list.len()
    }

    pub fn sort(&mut self, rng: &mut crate::prng::Prng) {
        self.sort_with(rng, false);
    }

    /// When `deterministic_ties` is true, preserves insertion order for tied actions
    /// instead of shuffling them.
    pub fn sort_with(&mut self, rng: &mut crate::prng::Prng, deterministic_ties: bool) {
        self.list.sort_by(compare_priority);

        if deterministic_ties {
            return;
        }

        let len = self.list.len();
        let mut i = 0;
        while i < len {
            let mut j = i + 1;
            while j < len
                && compare_priority(&self.list[i], &self.list[j]) == std::cmp::Ordering::Equal
            {
                j += 1;
            }
            if j - i > 1 {
                rng.shuffle(&mut self.list, i, j);
            }
            i = j;
        }
    }

    pub fn will_act(&self) -> bool {
        self.list.iter().any(|a| {
            matches!(
                a,
                Action::Move(_)
                    | Action::Switch(_)
                    | Action::Pokemon(PokemonAction {
                        choice: PokemonActionType::Shift,
                        ..
                    })
            )
        })
    }

    pub fn will_move(&self, pokemon: PokemonHandle) -> bool {
        self.list.iter().any(|a| {
            if let Action::Move(m) = a {
                m.pokemon == pokemon
            } else {
                false
            }
        })
    }

    pub fn cancel_action(&mut self, pokemon: PokemonHandle) -> bool {
        let before = self.list.len();
        self.list.retain(|a| a.pokemon() != Some(pokemon));
        self.list.len() != before
    }

    pub fn cancel_move(&mut self, pokemon: PokemonHandle) -> bool {
        if let Some(pos) = self.list.iter().position(|a| {
            if let Action::Move(m) = a {
                m.pokemon == pokemon
            } else {
                false
            }
        }) {
            self.list.remove(pos);
            true
        } else {
            false
        }
    }

    /// Inserts at a random position within the range of equal-priority entries.
    pub fn insert_in_order(&mut self, action: Action, rng: &mut crate::prng::Prng) {
        let first = self
            .list
            .iter()
            .position(|existing| {
                compare_priority(&action, existing) == std::cmp::Ordering::Less
                    || compare_priority(&action, existing) == std::cmp::Ordering::Equal
            })
            .unwrap_or(self.list.len());

        let last = self.list[first..]
            .iter()
            .position(|existing| compare_priority(&action, existing) == std::cmp::Ordering::Less)
            .map(|p| first + p)
            .unwrap_or(self.list.len());

        let pos = if last > first {
            first + rng.random_range(0, (last - first + 1) as u32) as usize
        } else {
            first
        };
        self.list.insert(pos, action);
    }
}

impl Default for BattleQueue {
    fn default() -> Self {
        Self::new()
    }
}

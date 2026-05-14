use crate::id::Id;

/// Once-per-battle "format mechanic" a move can trigger when used.
/// Mega Evolution is always available; Tera, Z-Move, and Dynamax are
/// gated on the per-battle [`MechanicGates`] config.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MechanicKind {
    Mega,
    Tera,
    ZMove,
    Dynamax,
}

/// Per-battle gates for Tera, Z-Move, and Dynamax. Mega Evolution is
/// not gated here — it is always available when a Mega Stone is held.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MechanicGates {
    pub tera: bool,
    pub zmove: bool,
    pub dynamax: bool,
}

/// A single-slot action choice for singles.
#[derive(Clone, Debug)]
pub enum ChoiceKind {
    Move {
        id: Id,
        mechanic: Option<MechanicKind>,
    },
    Switch(usize),
    Pass,
}

impl ChoiceKind {
    #[inline]
    pub fn move_simple(id: Id) -> Self {
        ChoiceKind::Move { id, mechanic: None }
    }

    #[inline]
    pub fn move_with_mechanic(id: Id, mechanic: MechanicKind) -> Self {
        ChoiceKind::Move {
            id,
            mechanic: Some(mechanic),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub enum MoveChoice {
    Move(&'static str),
    None,
}

/// Doubles variant of ChoiceKind: one action per active slot with an
/// optional target_loc for targeted moves.
#[derive(Clone, Debug)]
pub enum SlotAction {
    Move {
        move_id: Id,
        target_loc: i8,
        mechanic: Option<MechanicKind>,
    },
    Switch(usize),
    Pass,
}

impl SlotAction {
    #[inline]
    pub fn move_simple(move_id: Id, target_loc: i8) -> Self {
        SlotAction::Move {
            move_id,
            target_loc,
            mechanic: None,
        }
    }

    #[inline]
    pub fn move_with_mechanic(move_id: Id, target_loc: i8, mechanic: MechanicKind) -> Self {
        SlotAction::Move {
            move_id,
            target_loc,
            mechanic: Some(mechanic),
        }
    }
}

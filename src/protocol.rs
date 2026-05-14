//! Pipe-delimited text protocol for player commands (input) and the battle log (output).

use crate::types::SideId;

#[derive(Clone, Debug)]
pub enum InputCommand {
    /// Start the battle.
    Start,
    /// Set player options.
    Player {
        side: SideId,
        name: String,
        avatar: String,
        team: String,
    },
    /// Player choice (move/switch).
    Choose { side: SideId, choice: String },
    /// Force a win.
    ForceWin { side: SideId },
    /// Force a tie.
    ForceTie,
    /// Reseed the RNG.
    Reseed { seed: String },
}

/// Each variant corresponds to a `|type|` protocol line.
#[derive(Clone, Debug)]
pub enum BattleMessage {
    /// `|start` - Battle has started.
    Start,
    /// `|turn|N` - New turn.
    Turn(u32),
    /// `|win|PLAYER` - Player won.
    Win(String),
    /// `|tie` - Battle ended in a tie.
    Tie,
    /// `|teampreview` - Team preview phase.
    TeamPreview,
    /// `|request|JSON` - Request for player input.
    Request(String),

    /// `|move|POKEMON|MOVE|TARGET` - Pokemon used a move.
    Move {
        pokemon: String,
        move_name: String,
        target: String,
    },
    /// `|switch|POKEMON|DETAILS|HP` - Pokemon switched in.
    Switch {
        pokemon: String,
        details: String,
        hp: String,
    },
    /// `|drag|POKEMON|DETAILS|HP` - Pokemon was dragged in.
    Drag {
        pokemon: String,
        details: String,
        hp: String,
    },
    /// `|faint|POKEMON` - Pokemon fainted.
    Faint(String),

    /// `|-damage|POKEMON|HP|REASON` - Pokemon took damage.
    Damage {
        pokemon: String,
        hp: String,
        reason: Option<String>,
    },
    /// `|-heal|POKEMON|HP|REASON` - Pokemon was healed.
    Heal {
        pokemon: String,
        hp: String,
        reason: Option<String>,
    },

    /// `|-status|POKEMON|STATUS` - Pokemon gained a status.
    Status {
        pokemon: String,
        status: String,
        reason: Option<String>,
    },
    /// `|-curestatus|POKEMON|STATUS` - Pokemon's status was cured.
    CureStatus {
        pokemon: String,
        status: String,
        reason: Option<String>,
    },

    /// `|-boost|POKEMON|STAT|AMOUNT` - Pokemon's stat was boosted.
    Boost {
        pokemon: String,
        stat: String,
        amount: i8,
    },
    /// `|-unboost|POKEMON|STAT|AMOUNT` - Pokemon's stat was lowered.
    Unboost {
        pokemon: String,
        stat: String,
        amount: i8,
    },

    /// `|-supereffective|POKEMON` - Move was super effective.
    SuperEffective(String),
    /// `|-resisted|POKEMON` - Move was not very effective.
    Resisted(String),
    /// `|-immune|POKEMON` - Pokemon was immune.
    Immune(String),
    /// `|-crit|POKEMON` - Critical hit.
    Crit(String),
    /// `|-miss|POKEMON|TARGET` - Move missed.
    Miss { source: String, target: String },

    /// `|-fail|POKEMON|REASON` - Action failed.
    Fail {
        pokemon: String,
        reason: Option<String>,
    },
    /// `|-prepare|POKEMON|MOVE` - Pokemon is charging a two-turn move.
    Prepare { pokemon: String, move_name: String },

    /// `|-weather|WEATHER` - Weather changed.
    Weather {
        weather: String,
        reason: Option<String>,
    },
    /// `|-fieldstart|CONDITION` - Field condition started.
    FieldStart {
        condition: String,
        reason: Option<String>,
    },
    /// `|-fieldend|CONDITION` - Field condition ended.
    FieldEnd { condition: String },

    /// `|-sidestart|SIDE|CONDITION` - Side condition started.
    SideStart { side: String, condition: String },
    /// `|-sideend|SIDE|CONDITION` - Side condition ended.
    SideEnd { side: String, condition: String },

    /// `|-ability|POKEMON|ABILITY` - Ability activated.
    Ability { pokemon: String, ability: String },
    /// `|-endability|POKEMON|ABILITY` - Ability ended/changed.
    EndAbility { pokemon: String, ability: String },
    /// `|-item|POKEMON|ITEM` - Item revealed.
    Item {
        pokemon: String,
        item: String,
        reason: Option<String>,
    },
    /// `|-enditem|POKEMON|ITEM` - Item consumed/removed.
    EndItem {
        pokemon: String,
        item: String,
        reason: Option<String>,
    },

    /// `|detailschange|POKEMON|DETAILS` - Permanent forme change.
    DetailsChange { pokemon: String, details: String },
    /// `|-formechange|POKEMON|SPECIES` - Temporary forme change.
    FormeChange {
        pokemon: String,
        species: String,
        reason: Option<String>,
    },
    /// `|-mega|POKEMON|SPECIES|ITEM` - Mega evolution.
    Mega {
        pokemon: String,
        species: String,
        item: String,
    },
    /// `|-terastallize|POKEMON|TYPE` - Terastallization.
    Terastallize { pokemon: String, tera_type: String },

    /// `|-activate|POKEMON|EFFECT` - Effect activated.
    Activate { pokemon: String, effect: String },

    /// `|-start|POKEMON|EFFECT` - Volatile status started.
    VolatileStart { pokemon: String, effect: String },
    /// `|-end|POKEMON|EFFECT` - Volatile status ended.
    VolatileEnd { pokemon: String, effect: String },

    /// `|cant|POKEMON|REASON` - Pokemon can't move.
    Cant {
        pokemon: String,
        reason: String,
        move_name: Option<String>,
    },
    /// `|upkeep` - Residual effects phase.
    Upkeep,
    /// `|debug|MESSAGE` - Debug message.
    Debug(String),
    /// Raw protocol line (for anything not covered above).
    Raw(String),
}

impl BattleMessage {
    pub fn to_protocol(&self) -> String {
        match self {
            BattleMessage::Start => "|start".to_string(),
            BattleMessage::Turn(n) => format!("|turn|{}", n),
            BattleMessage::Win(name) => format!("|win|{}", name),
            BattleMessage::Tie => "|tie".to_string(),
            BattleMessage::TeamPreview => "|teampreview".to_string(),
            BattleMessage::Request(json) => format!("|request|{}", json),
            BattleMessage::Move {
                pokemon,
                move_name,
                target,
            } => {
                format!("|move|{}|{}|{}", pokemon, move_name, target)
            }
            BattleMessage::Switch {
                pokemon,
                details,
                hp,
            } => {
                format!("|switch|{}|{}|{}", pokemon, details, hp)
            }
            BattleMessage::Faint(pokemon) => format!("|faint|{}", pokemon),
            BattleMessage::Damage {
                pokemon,
                hp,
                reason,
            } => {
                let mut s = format!("|-damage|{}|{}", pokemon, hp);
                if let Some(r) = reason {
                    s.push_str(&format!("|{}", r));
                }
                s
            }
            BattleMessage::Heal {
                pokemon,
                hp,
                reason,
            } => {
                let mut s = format!("|-heal|{}|{}", pokemon, hp);
                if let Some(r) = reason {
                    s.push_str(&format!("|{}", r));
                }
                s
            }
            BattleMessage::SuperEffective(pokemon) => {
                format!("|-supereffective|{}", pokemon)
            }
            BattleMessage::Resisted(pokemon) => format!("|-resisted|{}", pokemon),
            BattleMessage::Immune(pokemon) => format!("|-immune|{}", pokemon),
            BattleMessage::Crit(pokemon) => format!("|-crit|{}", pokemon),
            BattleMessage::Status {
                pokemon,
                status,
                reason,
            } => {
                let mut s = format!("|-status|{}|{}", pokemon, status);
                if let Some(r) = reason {
                    s.push_str(&format!("|{}", r));
                }
                s
            }
            BattleMessage::CureStatus {
                pokemon,
                status,
                reason,
            } => {
                let mut s = format!("|-curestatus|{}|{}", pokemon, status);
                if let Some(r) = reason {
                    s.push_str(&format!("|{}", r));
                }
                s
            }
            BattleMessage::Boost {
                pokemon,
                stat,
                amount,
            } => {
                format!("|-boost|{}|{}|{}", pokemon, stat, amount)
            }
            BattleMessage::Unboost {
                pokemon,
                stat,
                amount,
            } => {
                format!("|-unboost|{}|{}|{}", pokemon, stat, amount)
            }
            BattleMessage::Fail { pokemon, reason } => {
                let mut s = format!("|-fail|{}", pokemon);
                if let Some(r) = reason {
                    s.push_str(&format!("|{}", r));
                }
                s
            }
            BattleMessage::Prepare { pokemon, move_name } => {
                format!("|-prepare|{}|{}", pokemon, move_name)
            }
            BattleMessage::Weather { weather, reason } => {
                let mut s = format!("|-weather|{}", weather);
                if let Some(r) = reason {
                    s.push_str(&format!("|{}", r));
                }
                s
            }
            BattleMessage::Upkeep => "|upkeep".to_string(),
            BattleMessage::Debug(msg) => format!("|debug|{}", msg),
            BattleMessage::Raw(line) => line.clone(),
            _ => format!("|raw|{:?}", self),
        }
    }
}

/// `p1a: Pikachu` (side + slot letter + name).
pub fn format_pokemon_ref(side: SideId, slot: usize, name: &str) -> String {
    let slot_char = (b'a' + slot as u8) as char;
    format!("{}{}: {}", side, slot_char, name)
}

/// `current/max` or `0 fnt`.
pub fn format_hp(hp: u32, maxhp: u32) -> String {
    if hp == 0 {
        "0 fnt".to_string()
    } else {
        format!("{}/{}", hp, maxhp)
    }
}

#[derive(Clone, Debug, Default)]
pub struct BattleLog {
    pub messages: Vec<BattleMessage>,
}

impl BattleLog {
    pub fn new() -> Self {
        BattleLog {
            messages: Vec::new(),
        }
    }

    pub fn add(&mut self, message: BattleMessage) {
        self.messages.push(message);
    }

    pub fn to_protocol(&self) -> String {
        self.messages
            .iter()
            .map(|m| m.to_protocol())
            .collect::<Vec<_>>()
            .join("\n")
    }
}

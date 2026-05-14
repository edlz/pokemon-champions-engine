//! Type effectiveness chart.

use crate::types::PokemonType;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effectiveness {
    Immune,
    Resist,
    Neutral,
    SuperEffective,
}

impl Effectiveness {
    /// Sentinel `-100` marks immunity; otherwise -1/0/+1 exponent.
    pub fn modifier(self) -> i8 {
        match self {
            Effectiveness::Immune => -100,
            Effectiveness::Resist => -1,
            Effectiveness::Neutral => 0,
            Effectiveness::SuperEffective => 1,
        }
    }

    pub fn is_immune(self) -> bool {
        self == Effectiveness::Immune
    }
}

#[derive(Clone)]
pub struct TypeChart {
    /// `chart[attacking][defending]` = effectiveness.
    chart: Vec<Vec<Effectiveness>>,
}

impl TypeChart {
    pub fn gen9() -> Self {
        use Effectiveness::*;
        use PokemonType::*;

        let types = PokemonType::all_standard();
        let n = types.len();
        let mut chart = vec![vec![Neutral; n]; n];

        let mut set = |atk: PokemonType, def: PokemonType, eff: Effectiveness| {
            let ai = type_index(atk);
            let di = type_index(def);
            chart[ai][di] = eff;
        };

        // Normal
        set(Normal, Rock, Resist);
        set(Normal, Ghost, Immune);
        set(Normal, Steel, Resist);

        // Fire
        set(Fire, Fire, Resist);
        set(Fire, Water, Resist);
        set(Fire, Grass, SuperEffective);
        set(Fire, Ice, SuperEffective);
        set(Fire, Bug, SuperEffective);
        set(Fire, Rock, Resist);
        set(Fire, Dragon, Resist);
        set(Fire, Steel, SuperEffective);

        // Water
        set(Water, Fire, SuperEffective);
        set(Water, Water, Resist);
        set(Water, Grass, Resist);
        set(Water, Ground, SuperEffective);
        set(Water, Rock, SuperEffective);
        set(Water, Dragon, Resist);

        // Electric
        set(Electric, Water, SuperEffective);
        set(Electric, Electric, Resist);
        set(Electric, Grass, Resist);
        set(Electric, Ground, Immune);
        set(Electric, Flying, SuperEffective);
        set(Electric, Dragon, Resist);

        // Grass
        set(Grass, Fire, Resist);
        set(Grass, Water, SuperEffective);
        set(Grass, Grass, Resist);
        set(Grass, Poison, Resist);
        set(Grass, Ground, SuperEffective);
        set(Grass, Flying, Resist);
        set(Grass, Bug, Resist);
        set(Grass, Rock, SuperEffective);
        set(Grass, Dragon, Resist);
        set(Grass, Steel, Resist);

        // Ice
        set(Ice, Fire, Resist);
        set(Ice, Water, Resist);
        set(Ice, Grass, SuperEffective);
        set(Ice, Ice, Resist);
        set(Ice, Ground, SuperEffective);
        set(Ice, Flying, SuperEffective);
        set(Ice, Dragon, SuperEffective);
        set(Ice, Steel, Resist);

        // Fighting
        set(Fighting, Normal, SuperEffective);
        set(Fighting, Ice, SuperEffective);
        set(Fighting, Poison, Resist);
        set(Fighting, Flying, Resist);
        set(Fighting, Psychic, Resist);
        set(Fighting, Bug, Resist);
        set(Fighting, Rock, SuperEffective);
        set(Fighting, Ghost, Immune);
        set(Fighting, Dark, SuperEffective);
        set(Fighting, Steel, SuperEffective);
        set(Fighting, Fairy, Resist);

        // Poison
        set(Poison, Grass, SuperEffective);
        set(Poison, Poison, Resist);
        set(Poison, Ground, Resist);
        set(Poison, Rock, Resist);
        set(Poison, Ghost, Resist);
        set(Poison, Steel, Immune);
        set(Poison, Fairy, SuperEffective);

        // Ground
        set(Ground, Fire, SuperEffective);
        set(Ground, Electric, SuperEffective);
        set(Ground, Grass, Resist);
        set(Ground, Poison, SuperEffective);
        set(Ground, Flying, Immune);
        set(Ground, Bug, Resist);
        set(Ground, Rock, SuperEffective);
        set(Ground, Steel, SuperEffective);

        // Flying
        set(Flying, Electric, Resist);
        set(Flying, Grass, SuperEffective);
        set(Flying, Fighting, SuperEffective);
        set(Flying, Bug, SuperEffective);
        set(Flying, Rock, Resist);
        set(Flying, Steel, Resist);

        // Psychic
        set(Psychic, Fighting, SuperEffective);
        set(Psychic, Poison, SuperEffective);
        set(Psychic, Psychic, Resist);
        set(Psychic, Dark, Immune);
        set(Psychic, Steel, Resist);

        // Bug
        set(Bug, Fire, Resist);
        set(Bug, Grass, SuperEffective);
        set(Bug, Fighting, Resist);
        set(Bug, Poison, Resist);
        set(Bug, Flying, Resist);
        set(Bug, Psychic, SuperEffective);
        set(Bug, Ghost, Resist);
        set(Bug, Dark, SuperEffective);
        set(Bug, Steel, Resist);
        set(Bug, Fairy, Resist);

        // Rock
        set(Rock, Fire, SuperEffective);
        set(Rock, Ice, SuperEffective);
        set(Rock, Fighting, Resist);
        set(Rock, Ground, Resist);
        set(Rock, Flying, SuperEffective);
        set(Rock, Bug, SuperEffective);
        set(Rock, Steel, Resist);

        // Ghost
        set(Ghost, Normal, Immune);
        set(Ghost, Psychic, SuperEffective);
        set(Ghost, Ghost, SuperEffective);
        set(Ghost, Dark, Resist);

        // Dragon
        set(Dragon, Dragon, SuperEffective);
        set(Dragon, Steel, Resist);
        set(Dragon, Fairy, Immune);

        // Dark
        set(Dark, Fighting, Resist);
        set(Dark, Psychic, SuperEffective);
        set(Dark, Ghost, SuperEffective);
        set(Dark, Dark, Resist);
        set(Dark, Fairy, Resist);

        // Steel
        set(Steel, Fire, Resist);
        set(Steel, Water, Resist);
        set(Steel, Electric, Resist);
        set(Steel, Ice, SuperEffective);
        set(Steel, Rock, SuperEffective);
        set(Steel, Steel, Resist);
        set(Steel, Fairy, SuperEffective);

        // Fairy
        set(Fairy, Fire, Resist);
        set(Fairy, Poison, Resist);
        set(Fairy, Fighting, SuperEffective);
        set(Fairy, Dragon, SuperEffective);
        set(Fairy, Dark, SuperEffective);
        set(Fairy, Steel, Resist);

        TypeChart { chart }
    }

    pub fn effectiveness(&self, attacking: PokemonType, defending: PokemonType) -> Effectiveness {
        let ai = type_index(attacking);
        let di = type_index(defending);
        if ai < self.chart.len() && di < self.chart[0].len() {
            self.chart[ai][di]
        } else {
            Effectiveness::Neutral
        }
    }

    /// Sum of effectiveness modifiers. Positive = super effective,
    /// negative = resisted, -100 = immune.
    pub fn calc_type_mod(&self, attacking: PokemonType, defending: &[PokemonType]) -> i8 {
        let mut total: i8 = 0;
        for &def_type in defending {
            let eff = self.effectiveness(attacking, def_type);
            if eff.is_immune() {
                return -100;
            }
            total = total.saturating_add(eff.modifier());
        }
        total
    }
}

fn type_index(t: PokemonType) -> usize {
    match t {
        PokemonType::Normal => 0,
        PokemonType::Fire => 1,
        PokemonType::Water => 2,
        PokemonType::Electric => 3,
        PokemonType::Grass => 4,
        PokemonType::Ice => 5,
        PokemonType::Fighting => 6,
        PokemonType::Poison => 7,
        PokemonType::Ground => 8,
        PokemonType::Flying => 9,
        PokemonType::Psychic => 10,
        PokemonType::Bug => 11,
        PokemonType::Rock => 12,
        PokemonType::Ghost => 13,
        PokemonType::Dragon => 14,
        PokemonType::Dark => 15,
        PokemonType::Steel => 16,
        PokemonType::Fairy => 17,
        PokemonType::Stellar => 18,
        PokemonType::Unknown => 19,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use PokemonType::*;

    #[test]
    fn basic_effectiveness() {
        let chart = TypeChart::gen9();
        assert_eq!(
            chart.effectiveness(Fire, Grass),
            Effectiveness::SuperEffective
        );
        assert_eq!(chart.effectiveness(Fire, Water), Effectiveness::Resist);
        assert_eq!(chart.effectiveness(Normal, Ghost), Effectiveness::Immune);
        assert_eq!(chart.effectiveness(Normal, Normal), Effectiveness::Neutral);
    }

    #[test]
    fn dual_type_effectiveness() {
        let chart = TypeChart::gen9();
        // Fire vs. Grass/Steel = 2 + 2 = 4x
        assert_eq!(chart.calc_type_mod(Fire, &[Grass, Steel]), 2);
        // Ground vs. Fire/Flying = immune
        assert_eq!(chart.calc_type_mod(Ground, &[Fire, Flying]), -100);
    }

    // -- Full immunity matrix --

    #[test]
    fn all_immunities() {
        let chart = TypeChart::gen9();
        let immunities = [
            (Normal, Ghost),
            (Fighting, Ghost),
            (Poison, Steel),
            (Ground, Flying),
            (Electric, Ground),
            (Psychic, Dark),
            (Ghost, Normal),
            (Dragon, Fairy),
        ];
        for (atk, def) in immunities {
            assert_eq!(
                chart.effectiveness(atk, def),
                Effectiveness::Immune,
                "{:?} should be immune to {:?}",
                def,
                atk
            );
        }
    }

    // -- Stealth Rock damage tiers (ported from test/sim/moves/stealthrock.js) --

    #[test]
    fn stealth_rock_damage_tiers() {
        let chart = TypeChart::gen9();

        // Volcarona (Bug/Fire) = 4x weak to Rock
        assert_eq!(chart.calc_type_mod(Rock, &[Bug, Fire]), 2);

        // Staraptor (Normal/Flying) = 2x weak to Rock
        assert_eq!(chart.calc_type_mod(Rock, &[Normal, Flying]), 1);

        // Chansey (Normal) = 1x neutral to Rock
        assert_eq!(chart.calc_type_mod(Rock, &[Normal]), 0);

        // Hitmonchan (Fighting) = 0.5x resists Rock
        assert_eq!(chart.calc_type_mod(Rock, &[Fighting]), -1);

        // Steelix (Steel/Ground) = 0.25x resists Rock
        assert_eq!(chart.calc_type_mod(Rock, &[Steel, Ground]), -2);
    }

    // -- All super-effective matchups for common attacking types --

    #[test]
    fn fire_super_effective() {
        let chart = TypeChart::gen9();
        for def in [Grass, Ice, Bug, Steel] {
            assert_eq!(
                chart.effectiveness(Fire, def),
                Effectiveness::SuperEffective,
                "Fire should be super effective against {:?}",
                def
            );
        }
    }

    #[test]
    fn water_super_effective() {
        let chart = TypeChart::gen9();
        for def in [Fire, Ground, Rock] {
            assert_eq!(
                chart.effectiveness(Water, def),
                Effectiveness::SuperEffective,
                "Water should be super effective against {:?}",
                def
            );
        }
    }

    #[test]
    fn grass_super_effective() {
        let chart = TypeChart::gen9();
        for def in [Water, Ground, Rock] {
            assert_eq!(
                chart.effectiveness(Grass, def),
                Effectiveness::SuperEffective,
                "Grass should be super effective against {:?}",
                def
            );
        }
    }

    #[test]
    fn fighting_super_effective() {
        let chart = TypeChart::gen9();
        for def in [Normal, Ice, Rock, Dark, Steel] {
            assert_eq!(
                chart.effectiveness(Fighting, def),
                Effectiveness::SuperEffective,
                "Fighting should be super effective against {:?}",
                def
            );
        }
    }

    #[test]
    fn fairy_super_effective() {
        let chart = TypeChart::gen9();
        for def in [Fighting, Dragon, Dark] {
            assert_eq!(
                chart.effectiveness(Fairy, def),
                Effectiveness::SuperEffective,
                "Fairy should be super effective against {:?}",
                def
            );
        }
    }

    // -- Common competitive type matchups --

    #[test]
    fn ice_beam_vs_garchomp() {
        let chart = TypeChart::gen9();
        // Garchomp is Dragon/Ground, Ice is 2x to both = 4x
        assert_eq!(chart.calc_type_mod(Ice, &[Dragon, Ground]), 2);
    }

    #[test]
    fn earthquake_vs_heatran() {
        let chart = TypeChart::gen9();
        // Heatran is Fire/Steel, Ground is 2x to both = 4x
        assert_eq!(chart.calc_type_mod(Ground, &[Fire, Steel]), 2);
    }

    #[test]
    fn thunderbolt_vs_gyarados() {
        let chart = TypeChart::gen9();
        // Gyarados is Water/Flying, Electric is 2x to both = 4x
        assert_eq!(chart.calc_type_mod(Electric, &[Water, Flying]), 2);
    }

    #[test]
    fn ground_vs_rotom_wash() {
        let chart = TypeChart::gen9();
        // Rotom-Wash is Electric/Water, Ground is 2x Electric but Water is neutral = 2x
        // Actually: Electric is immune to Ground. Wait, Rotom-Wash has Levitate which provides
        // immunity, but we're testing type chart only. Electric resists Ground? No.
        // Ground is super effective vs Electric (+1) and neutral vs Water (0) = +1
        assert_eq!(chart.calc_type_mod(Ground, &[Electric, Water]), 1);
    }

    #[test]
    fn unknown_type_is_neutral() {
        let chart = TypeChart::gen9();
        // Unknown (???) type should be neutral against everything
        assert_eq!(
            chart.effectiveness(PokemonType::Unknown, Normal),
            Effectiveness::Neutral
        );
    }
}

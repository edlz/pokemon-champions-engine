//! Conversion between packed team strings, human-readable team export format, and `PokemonSet`s.

use crate::dex::Dex;
use crate::id::Id;
use crate::pokemon_set::PokemonSet;
use crate::stats::{Nature, StatName, StatsTable};
use crate::types::Gender;

/// Like `Id::new` but preserves case. Strips all non-alphanumeric characters.
pub fn pack_name(name: &str) -> String {
    name.chars().filter(|c| c.is_ascii_alphanumeric()).collect()
}

/// Recovers a display name from a packed ID, consulting `dex` first.
pub fn unpack_name(name: &str, dex: Option<&Dex>) -> String {
    if name.is_empty() {
        return String::new();
    }
    if let Some(dex) = dex {
        let id = Id::new(name);
        if let Some(species) = dex.get_species(&id) {
            return species.name.clone();
        }
        if let Some(mv) = dex.get_move(&id) {
            return mv.name.clone();
        }
        if let Some(item) = dex.get_item(&id) {
            return item.name.clone();
        }
        if let Some(ability) = dex.get_ability(&id) {
            return ability.name.clone();
        }
    }
    // Insert spaces between letter/digit boundaries and around uppercase.
    let mut out = String::with_capacity(name.len() + 8);
    for (i, ch) in name.chars().enumerate() {
        if i > 0 && ch.is_ascii_uppercase() {
            out.push(' ');
        } else if i > 0 {
            let prev = name.as_bytes()[i - 1] as char;
            if prev.is_ascii_digit() != ch.is_ascii_digit() {
                out.push(' ');
            }
        }
        out.push(ch);
    }
    while out.contains("  ") {
        out = out.replace("  ", " ");
    }
    out.trim().to_string()
}

fn parse_stat_name(s: &str) -> Option<StatName> {
    match s.trim() {
        "HP" | "hp" => Some(StatName::Hp),
        "Atk" | "atk" => Some(StatName::Atk),
        "Def" | "def" => Some(StatName::Def),
        "SpA" | "spa" | "SAtk" | "satk" => Some(StatName::SpA),
        "SpD" | "spd" | "SDef" | "sdef" => Some(StatName::SpD),
        "Spe" | "spe" | "Spd" => Some(StatName::Spe),
        _ => None,
    }
}

fn stat_short_name(stat: StatName) -> &'static str {
    match stat {
        StatName::Hp => "HP",
        StatName::Atk => "Atk",
        StatName::Def => "Def",
        StatName::SpA => "SpA",
        StatName::SpD => "SpD",
        StatName::Spe => "Spe",
    }
}

fn parse_gender(s: &str) -> Gender {
    match s {
        "M" => Gender::Male,
        "F" => Gender::Female,
        _ => Gender::Genderless,
    }
}

/// Falls back to Hardy.
fn parse_nature(s: &str) -> Nature {
    if s.is_empty() {
        return Nature::default();
    }
    match s {
        "Adamant" | "adamant" => Nature::Adamant,
        "Bashful" | "bashful" => Nature::Bashful,
        "Bold" | "bold" => Nature::Bold,
        "Brave" | "brave" => Nature::Brave,
        "Calm" | "calm" => Nature::Calm,
        "Careful" | "careful" => Nature::Careful,
        "Docile" | "docile" => Nature::Docile,
        "Gentle" | "gentle" => Nature::Gentle,
        "Hardy" | "hardy" => Nature::Hardy,
        "Hasty" | "hasty" => Nature::Hasty,
        "Impish" | "impish" => Nature::Impish,
        "Jolly" | "jolly" => Nature::Jolly,
        "Lax" | "lax" => Nature::Lax,
        "Lonely" | "lonely" => Nature::Lonely,
        "Mild" | "mild" => Nature::Mild,
        "Modest" | "modest" => Nature::Modest,
        "Naive" | "naive" => Nature::Naive,
        "Naughty" | "naughty" => Nature::Naughty,
        "Quiet" | "quiet" => Nature::Quiet,
        "Quirky" | "quirky" => Nature::Quirky,
        "Rash" | "rash" => Nature::Rash,
        "Relaxed" | "relaxed" => Nature::Relaxed,
        "Sassy" | "sassy" => Nature::Sassy,
        "Serious" | "serious" => Nature::Serious,
        "Timid" | "timid" => Nature::Timid,
        _ => Nature::default(),
    }
}

fn nature_name(nature: Nature) -> &'static str {
    match nature {
        Nature::Adamant => "Adamant",
        Nature::Bashful => "Bashful",
        Nature::Bold => "Bold",
        Nature::Brave => "Brave",
        Nature::Calm => "Calm",
        Nature::Careful => "Careful",
        Nature::Docile => "Docile",
        Nature::Gentle => "Gentle",
        Nature::Hardy => "Hardy",
        Nature::Hasty => "Hasty",
        Nature::Impish => "Impish",
        Nature::Jolly => "Jolly",
        Nature::Lax => "Lax",
        Nature::Lonely => "Lonely",
        Nature::Mild => "Mild",
        Nature::Modest => "Modest",
        Nature::Naive => "Naive",
        Nature::Naughty => "Naughty",
        Nature::Quiet => "Quiet",
        Nature::Quirky => "Quirky",
        Nature::Rash => "Rash",
        Nature::Relaxed => "Relaxed",
        Nature::Sassy => "Sassy",
        Nature::Serious => "Serious",
        Nature::Timid => "Timid",
    }
}

/// Pipe-delimited packed team string with `]` separating sets.
pub fn pack(team: &[PokemonSet]) -> String {
    if team.is_empty() {
        return String::new();
    }

    fn get_iv(ivs: &StatsTable, stat: StatName) -> String {
        let v = ivs.get(stat);
        if v == 31 {
            String::new()
        } else {
            v.to_string()
        }
    }

    let mut buf = String::new();

    for (idx, set) in team.iter().enumerate() {
        if idx > 0 {
            buf.push(']');
        }

        let name = if set.name.is_empty() {
            &set.species
        } else {
            &set.name
        };
        buf.push_str(name);

        let species_src = if set.species.is_empty() {
            &set.name
        } else {
            &set.species
        };
        let id = pack_name(species_src);
        let name_src = if set.name.is_empty() {
            &set.species
        } else {
            &set.name
        };
        buf.push('|');
        if pack_name(name_src) != id {
            buf.push_str(&id);
        }

        buf.push('|');
        buf.push_str(&pack_name(&set.item));

        buf.push('|');
        buf.push_str(&pack_name(&set.ability));

        buf.push('|');
        let moves: Vec<String> = set.moves.iter().map(|m| pack_name(m)).collect();
        buf.push_str(&moves.join(","));

        // Default Hardy is encoded as the empty field.
        buf.push('|');
        let nat = nature_name(set.nature);
        if set.nature != Nature::Hardy {
            buf.push_str(nat);
        }

        let evs = &set.evs;
        let ev_str = format!(
            "{},{},{},{},{},{}",
            if evs.hp != 0 {
                evs.hp.to_string()
            } else {
                String::new()
            },
            if evs.atk != 0 {
                evs.atk.to_string()
            } else {
                String::new()
            },
            if evs.def != 0 {
                evs.def.to_string()
            } else {
                String::new()
            },
            if evs.spa != 0 {
                evs.spa.to_string()
            } else {
                String::new()
            },
            if evs.spd != 0 {
                evs.spd.to_string()
            } else {
                String::new()
            },
            if evs.spe != 0 {
                evs.spe.to_string()
            } else {
                String::new()
            },
        );
        buf.push('|');
        if ev_str != ",,,,," {
            buf.push_str(&ev_str);
        }

        buf.push('|');
        match set.gender {
            Gender::Male => buf.push('M'),
            Gender::Female => buf.push('F'),
            Gender::Genderless => {}
        }

        let ivs = &set.ivs;
        let iv_str = format!(
            "{},{},{},{},{},{}",
            get_iv(ivs, StatName::Hp),
            get_iv(ivs, StatName::Atk),
            get_iv(ivs, StatName::Def),
            get_iv(ivs, StatName::SpA),
            get_iv(ivs, StatName::SpD),
            get_iv(ivs, StatName::Spe),
        );
        buf.push('|');
        if iv_str != ",,,,," {
            buf.push_str(&iv_str);
        }

        buf.push('|');
        if set.shiny {
            buf.push('S');
        }

        buf.push('|');
        if set.level != 100 {
            buf.push_str(&set.level.to_string());
        }

        buf.push('|');
        if set.happiness != 255 {
            buf.push_str(&set.happiness.to_string());
        }

        // Trailing misc: hpType, pokeball, gigantamax, dynamaxLevel, teraType.
        let has_misc = set.pokeball.is_some()
            || set.hp_type.is_some()
            || set.gigantamax
            || (set.dynamax_level.is_some() && set.dynamax_level != Some(10))
            || set.tera_type.is_some();

        if has_misc {
            buf.push(',');
            if let Some(ref hp_type) = set.hp_type {
                buf.push_str(hp_type);
            }
            buf.push(',');
            if let Some(ref pokeball) = set.pokeball {
                buf.push_str(&pack_name(pokeball));
            }
            buf.push(',');
            if set.gigantamax {
                buf.push('G');
            }
            buf.push(',');
            if let Some(dl) = set.dynamax_level {
                if dl != 10 {
                    buf.push_str(&dl.to_string());
                }
            }
            buf.push(',');
            if let Some(ref tera_type) = set.tera_type {
                buf.push_str(tera_type);
            }
        }
    }

    buf
}

/// Returns `None` if the string is empty or malformed.
pub fn unpack(buf: &str) -> Option<Vec<PokemonSet>> {
    unpack_with_dex(buf, None)
}

pub fn unpack_with_dex(buf: &str, dex: Option<&Dex>) -> Option<Vec<PokemonSet>> {
    if buf.is_empty() {
        return None;
    }

    let mut team = Vec::new();
    let mut i: usize = 0;

    for _count in 0..24 {
        let mut set = PokemonSet::default();

        let j = buf[i..].find('|')?;
        set.name = buf[i..i + j].to_string();
        i = i + j + 1;

        let j = buf[i..].find('|')?;
        let species_raw = &buf[i..i + j];
        set.species = if species_raw.is_empty() {
            set.name.clone()
        } else {
            unpack_name(species_raw, dex)
        };
        i = i + j + 1;

        let j = buf[i..].find('|')?;
        set.item = unpack_name(&buf[i..i + j], dex);
        i = i + j + 1;

        let j = buf[i..].find('|')?;
        let ability_raw = &buf[i..i + j];
        // Slot markers '0','1','H','S','' need a Dex to resolve; without one, keep raw.
        set.ability = if ability_raw.is_empty()
            || ability_raw == "0"
            || ability_raw == "1"
            || ability_raw == "H"
            || ability_raw == "S"
        {
            ability_raw.to_string()
        } else {
            unpack_name(ability_raw, dex)
        };
        i = i + j + 1;

        let j = buf[i..].find('|')?;
        let moves_raw = &buf[i..i + j];
        set.moves = moves_raw
            .split(',')
            .take(24)
            .map(|m| unpack_name(m, dex))
            .filter(|m| !m.is_empty())
            .collect();
        i = i + j + 1;

        let j = buf[i..].find('|')?;
        set.nature = parse_nature(&buf[i..i + j]);
        i = i + j + 1;

        let j = buf[i..].find('|')?;
        if i + j > i {
            let evs_raw: Vec<&str> = buf[i..i + j].split(',').take(6).collect();
            set.evs = StatsTable {
                hp: evs_raw.first().and_then(|s| s.parse().ok()).unwrap_or(0),
                atk: evs_raw.get(1).and_then(|s| s.parse().ok()).unwrap_or(0),
                def: evs_raw.get(2).and_then(|s| s.parse().ok()).unwrap_or(0),
                spa: evs_raw.get(3).and_then(|s| s.parse().ok()).unwrap_or(0),
                spd: evs_raw.get(4).and_then(|s| s.parse().ok()).unwrap_or(0),
                spe: evs_raw.get(5).and_then(|s| s.parse().ok()).unwrap_or(0),
            };
        }
        i = i + j + 1;

        let j = buf[i..].find('|')?;
        if i + j > i {
            set.gender = parse_gender(&buf[i..i + j]);
        }
        i = i + j + 1;

        let j = buf[i..].find('|')?;
        if i + j > i {
            let ivs_raw: Vec<&str> = buf[i..i + j].split(',').take(6).collect();
            set.ivs = StatsTable {
                hp: parse_iv(ivs_raw.first().copied()),
                atk: parse_iv(ivs_raw.get(1).copied()),
                def: parse_iv(ivs_raw.get(2).copied()),
                spa: parse_iv(ivs_raw.get(3).copied()),
                spd: parse_iv(ivs_raw.get(4).copied()),
                spe: parse_iv(ivs_raw.get(5).copied()),
            };
        }
        i = i + j + 1;

        let j = buf[i..].find('|')?;
        if i + j > i {
            set.shiny = true;
        }
        i = i + j + 1;

        let j = buf[i..].find('|')?;
        if i + j > i {
            if let Ok(lvl) = buf[i..i + j].parse::<u8>() {
                set.level = lvl;
            }
        }
        i = i + j + 1;

        // happiness + misc; `]` separates sets, else end-of-string.
        let j = buf[i..].find(']');
        let misc_str = match j {
            Some(j) => &buf[i..i + j],
            None => &buf[i..],
        };

        if !misc_str.is_empty() {
            let misc: Vec<&str> = misc_str.split(',').take(6).collect();
            if let Some(h) = misc.first() {
                if !h.is_empty() {
                    set.happiness = h.parse().unwrap_or(255);
                }
            }
            if let Some(&hp_type) = misc.get(1) {
                if !hp_type.is_empty() {
                    set.hp_type = Some(hp_type.to_string());
                }
            }
            if let Some(&pokeball) = misc.get(2) {
                if !pokeball.is_empty() {
                    set.pokeball = Some(unpack_name(pokeball, dex));
                }
            }
            if let Some(&gmax) = misc.get(3) {
                if !gmax.is_empty() {
                    set.gigantamax = true;
                }
            }
            if let Some(&dl) = misc.get(4) {
                if !dl.is_empty() {
                    set.dynamax_level = Some(dl.parse().unwrap_or(10));
                } else {
                    set.dynamax_level = Some(10);
                }
            }
            if let Some(&tera) = misc.get(5) {
                if !tera.is_empty() {
                    set.tera_type = Some(tera.to_string());
                }
            }
        }

        team.push(set);

        match j {
            None => break,
            Some(j) => i = i + j + 1,
        }
    }

    Some(team)
}

/// Empty/missing field means 31 (the default IV).
fn parse_iv(s: Option<&str>) -> u16 {
    match s {
        Some("") | None => 31,
        Some(v) => v.parse().unwrap_or(0),
    }
}

#[derive(Clone, Debug, Default)]
pub struct ExportOptions {
    pub hide_stats: bool,
    /// Always use species name in place of nicknames.
    pub remove_nicknames: bool,
}

pub fn export(team: &[PokemonSet], options: &ExportOptions) -> String {
    let mut output = String::new();
    for set in team {
        output.push_str(&export_set(set, options));
        output.push('\n');
    }
    output
}

pub fn export_set(set: &PokemonSet, options: &ExportOptions) -> String {
    let mut out = String::new();

    if !set.name.is_empty() && set.name != set.species && !options.remove_nicknames {
        out.push_str(&format!("{} ({})", set.name, set.species));
    } else {
        out.push_str(&set.species);
    }
    if set.gender == Gender::Male {
        out.push_str(" (M)");
    }
    if set.gender == Gender::Female {
        out.push_str(" (F)");
    }
    if !set.item.is_empty() {
        out.push_str(&format!(" @ {}", set.item));
    }
    out.push_str("  \n");

    if !set.ability.is_empty() {
        out.push_str(&format!("Ability: {}  \n", set.ability));
    }

    if set.level != 100 {
        out.push_str(&format!("Level: {}  \n", set.level));
    }
    if set.shiny {
        out.push_str("Shiny: Yes  \n");
    }
    if set.happiness != 255 {
        out.push_str(&format!("Happiness: {}  \n", set.happiness));
    }
    if let Some(ref pokeball) = set.pokeball {
        out.push_str(&format!("Pokeball: {}  \n", pokeball));
    }
    if let Some(ref hp_type) = set.hp_type {
        out.push_str(&format!("Hidden Power: {}  \n", hp_type));
    }
    if let Some(dl) = set.dynamax_level {
        if dl != 10 {
            out.push_str(&format!("Dynamax Level: {}  \n", dl));
        }
    }
    if set.gigantamax {
        out.push_str("Gigantamax: Yes  \n");
    }
    if let Some(ref tera_type) = set.tera_type {
        out.push_str(&format!("Tera Type: {}  \n", tera_type));
    }

    if !options.hide_stats {
        let ev_parts: Vec<String> = StatName::all()
            .iter()
            .filter_map(|&stat| {
                let v = set.evs.get(stat);
                if v != 0 {
                    Some(format!("{} {}", v, stat_short_name(stat)))
                } else {
                    None
                }
            })
            .collect();
        if !ev_parts.is_empty() {
            out.push_str(&format!("EVs: {}  \n", ev_parts.join(" / ")));
        }

        if set.nature != Nature::Hardy {
            out.push_str(&format!("{} Nature  \n", nature_name(set.nature)));
        }

        let iv_parts: Vec<String> = StatName::all()
            .iter()
            .filter_map(|&stat| {
                let v = set.ivs.get(stat);
                if v != 31 {
                    Some(format!("{} {}", v, stat_short_name(stat)))
                } else {
                    None
                }
            })
            .collect();
        if !iv_parts.is_empty() {
            out.push_str(&format!("IVs: {}  \n", iv_parts.join(" / ")));
        }
    }

    for mov in &set.moves {
        let mut display = mov.clone();
        if display.starts_with("Hidden Power ")
            && display.len() > 13
            && display.as_bytes()[13] != b'['
        {
            display = format!("Hidden Power [{}]", &mov[13..]);
        }
        out.push_str(&format!("- {}  \n", display));
    }

    out
}

/// Accepts either packed or human-readable export format. Returns `None` only if empty.
pub fn import(buffer: &str) -> Option<Vec<PokemonSet>> {
    let trimmed = buffer.trim();
    if trimmed.is_empty() {
        return None;
    }

    let lines: Vec<&str> = buffer.lines().collect();

    if lines.len() == 1 && lines[0].contains('|') {
        return unpack(lines[0]);
    }

    let mut sets: Vec<PokemonSet> = Vec::new();
    let mut cur_set: Option<usize> = None;

    for line in &lines {
        let line = line.trim();
        if line.is_empty() || line == "---" {
            cur_set = None;
        } else if line.starts_with("===") {
            // team backup separator
        } else if cur_set.is_none() {
            // Malformed exports may drop the species line. A label-shaped line
            // ("Level:", "Ability:", "- Move") is never a species — attach it to the
            // previous set if any, otherwise drop.
            if is_continuation_line(line) {
                if let Some(prev) = sets.len().checked_sub(1) {
                    parse_exported_team_line(line, false, &mut sets[prev]);
                    cur_set = Some(prev);
                }
            } else {
                let mut set = PokemonSet::default();
                set.evs = StatsTable::default();
                parse_exported_team_line(line, true, &mut set);
                sets.push(set);
                cur_set = Some(sets.len() - 1);
            }
        } else {
            let idx = cur_set.unwrap();
            parse_exported_team_line(line, false, &mut sets[idx]);
        }
    }

    Some(sets)
}

/// Lines that must never be parsed as a species first-line.
fn is_continuation_line(line: &str) -> bool {
    line.starts_with("- ")
        || line.starts_with("Ability: ")
        || line.starts_with("Trait: ")
        || line == "Shiny: Yes"
        || line.starts_with("Level: ")
        || line.starts_with("Happiness: ")
        || line.starts_with("Pokeball: ")
        || line.starts_with("Hidden Power: ")
        || line.starts_with("Tera Type: ")
        || line == "Gigantamax: Yes"
        || line.starts_with("Dynamax Level: ")
        || line.starts_with("EVs: ")
        || line.starts_with("IVs: ")
        || line.ends_with(" Nature")
}

fn parse_exported_team_line(line: &str, is_first_line: bool, set: &mut PokemonSet) {
    if is_first_line {
        let mut line = line.to_string();

        if let Some(at_pos) = line.find(" @ ") {
            let item = line[at_pos + 3..].to_string();
            line = line[..at_pos].to_string();
            set.item = item;
        }

        if line.ends_with(" (M)") {
            set.gender = Gender::Male;
            line = line[..line.len() - 4].to_string();
        }
        if line.ends_with(" (F)") {
            set.gender = Gender::Female;
            line = line[..line.len() - 4].to_string();
        }

        // "Name (Species)" or just "Species"
        if line.ends_with(')') && line.contains('(') {
            if let Some(paren_pos) = line.rfind('(') {
                let species = line[paren_pos + 1..line.len() - 1].trim().to_string();
                let name = line[..paren_pos].trim().to_string();
                set.species = species;
                set.name = name;
            }
        } else {
            set.species = line.trim().to_string();
            set.name = String::new();
        }
    } else if let Some(rest) = line
        .strip_prefix("Trait: ")
        .or_else(|| line.strip_prefix("Ability: "))
    {
        set.ability = rest.to_string();
    } else if line == "Shiny: Yes" {
        set.shiny = true;
    } else if let Some(rest) = line.strip_prefix("Level: ") {
        if let Ok(lvl) = rest.parse::<u8>() {
            set.level = lvl;
        }
    } else if let Some(rest) = line.strip_prefix("Happiness: ") {
        if let Ok(h) = rest.parse::<u8>() {
            set.happiness = h;
        }
    } else if let Some(rest) = line.strip_prefix("Pokeball: ") {
        set.pokeball = Some(rest.to_string());
    } else if let Some(rest) = line.strip_prefix("Hidden Power: ") {
        set.hp_type = Some(rest.to_string());
    } else if let Some(rest) = line.strip_prefix("Tera Type: ") {
        set.tera_type = Some(rest.to_string());
    } else if line == "Gigantamax: Yes" {
        set.gigantamax = true;
    } else if let Some(rest) = line.strip_prefix("Dynamax Level: ") {
        if let Ok(dl) = rest.parse::<u8>() {
            set.dynamax_level = Some(dl);
        }
    } else if let Some(rest) = line.strip_prefix("EVs: ") {
        set.evs = StatsTable::default();
        for part in rest.split('/') {
            let part = part.trim();
            let mut parts = part.splitn(2, ' ');
            if let (Some(val_str), Some(stat_str)) = (parts.next(), parts.next()) {
                if let (Ok(val), Some(stat)) = (val_str.parse::<u16>(), parse_stat_name(stat_str)) {
                    set.evs.set(stat, val);
                }
            }
        }
    } else if let Some(rest) = line.strip_prefix("IVs: ") {
        set.ivs = crate::stats::default_ivs();
        for part in rest.split('/') {
            let part = part.trim();
            let mut parts = part.splitn(2, ' ');
            if let (Some(val_str), Some(stat_str)) = (parts.next(), parts.next()) {
                let val = val_str.parse::<u16>().unwrap_or(31);
                if let Some(stat) = parse_stat_name(stat_str) {
                    set.ivs.set(stat, val);
                }
            }
        }
    } else if line.contains("Nature") || line.contains("nature") {
        let nature_end = line.find(" Nature").or_else(|| line.find(" nature"));
        if let Some(idx) = nature_end {
            let nat_str = &line[..idx];
            if nat_str != "undefined" {
                set.nature = parse_nature(nat_str);
            }
        }
    } else if line.starts_with('-') || line.starts_with('~') {
        let rest = if line.len() > 1 && line.as_bytes()[1] == b' ' {
            &line[2..]
        } else {
            &line[1..]
        };

        let mut mov = rest.to_string();

        if mov.starts_with("Hidden Power [") {
            if let Some(end) = mov.find(']') {
                let hp_type = mov[14..end].to_string();
                mov = format!("Hidden Power {}", hp_type);
            }
        }

        if mov == "Frustration" && set.happiness == 255 {
            set.happiness = 0;
        }

        set.moves.push(mov);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stats::default_ivs;

    fn sample_set() -> PokemonSet {
        PokemonSet {
            name: String::new(),
            species: "Garchomp".to_string(),
            item: "Life Orb".to_string(),
            ability: "Rough Skin".to_string(),
            moves: vec![
                "Earthquake".to_string(),
                "Swords Dance".to_string(),
                "Stone Edge".to_string(),
                "Scale Shot".to_string(),
            ],
            nature: Nature::Jolly,
            evs: StatsTable {
                hp: 0,
                atk: 252,
                def: 0,
                spa: 0,
                spd: 4,
                spe: 252,
            },
            ivs: default_ivs(),
            level: 100,
            gender: Gender::Male,
            shiny: false,
            happiness: 255,
            hp_type: None,
            pokeball: None,
            gigantamax: false,
            tera_type: None,
            dynamax_level: None,
        }
    }

    #[test]
    fn pack_name_strips_non_alnum() {
        assert_eq!(pack_name("Life Orb"), "LifeOrb");
        assert_eq!(pack_name("Rough Skin"), "RoughSkin");
        assert_eq!(pack_name("Swords Dance"), "SwordsDance");
        assert_eq!(pack_name(""), "");
    }

    #[test]
    fn pack_and_unpack_roundtrip() {
        let team = vec![sample_set()];
        let packed = pack(&team);
        let unpacked = unpack(&packed).expect("unpack should succeed");
        assert_eq!(unpacked.len(), 1);
        let s = &unpacked[0];
        assert_eq!(s.name, "Garchomp");
        // Species comes from unpack_name which inserts spaces heuristically
        assert_eq!(s.nature, Nature::Jolly);
        assert_eq!(s.evs.atk, 252);
        assert_eq!(s.evs.spe, 252);
        assert_eq!(s.evs.spd, 4);
        assert_eq!(s.gender, Gender::Male);
        assert_eq!(s.moves.len(), 4);
    }

    #[test]
    fn pack_multiple_sets() {
        let mut set2 = sample_set();
        set2.species = "Corviknight".to_string();
        set2.item = "Leftovers".to_string();
        set2.ability = "Pressure".to_string();
        set2.moves = vec!["Brave Bird".to_string(), "Roost".to_string()];
        set2.nature = Nature::Impish;
        set2.gender = Gender::Female;
        let team = vec![sample_set(), set2];
        let packed = pack(&team);
        assert!(packed.contains(']'), "multiple sets should be ]-delimited");
        let unpacked = unpack(&packed).expect("unpack should succeed");
        assert_eq!(unpacked.len(), 2);
    }

    #[test]
    fn unpack_empty_returns_none() {
        assert!(unpack("").is_none());
    }

    #[test]
    fn export_and_import_roundtrip() {
        let team = vec![sample_set()];
        let exported = export(&team, &ExportOptions::default());
        assert!(exported.contains("Garchomp"));
        assert!(exported.contains("@ Life Orb"));
        assert!(exported.contains("Jolly Nature"));
        assert!(exported.contains("252 Atk"));
        assert!(exported.contains("- Earthquake"));

        let imported = import(&exported).expect("import should succeed");
        assert_eq!(imported.len(), 1);
        let s = &imported[0];
        assert_eq!(s.species, "Garchomp");
        assert_eq!(s.item, "Life Orb");
        assert_eq!(s.nature, Nature::Jolly);
        assert_eq!(s.evs.atk, 252);
        assert_eq!(s.moves.len(), 4);
    }

    #[test]
    fn export_with_nickname() {
        let mut set = sample_set();
        set.name = "Chompy".to_string();
        let exported = export_set(&set, &ExportOptions::default());
        assert!(exported.starts_with("Chompy (Garchomp)"));
    }

    #[test]
    fn export_hides_stats_when_requested() {
        let set = sample_set();
        let exported = export_set(
            &set,
            &ExportOptions {
                hide_stats: true,
                ..Default::default()
            },
        );
        assert!(!exported.contains("EVs:"));
        assert!(!exported.contains("Nature"));
        assert!(!exported.contains("IVs:"));
    }

    #[test]
    fn export_removes_nicknames_when_requested() {
        let mut set = sample_set();
        set.name = "Chompy".to_string();
        let exported = export_set(
            &set,
            &ExportOptions {
                remove_nicknames: true,
                ..Default::default()
            },
        );
        assert!(exported.starts_with("Garchomp"));
        assert!(!exported.contains("Chompy"));
    }

    #[test]
    fn import_packed_format_single_line() {
        let team = vec![sample_set()];
        let packed = pack(&team);
        let imported = import(&packed).expect("import should handle packed format");
        assert_eq!(imported.len(), 1);
    }

    #[test]
    fn pack_shiny_and_level() {
        let mut set = sample_set();
        set.shiny = true;
        set.level = 50;
        let packed = pack(&[set]);
        let unpacked = unpack(&packed).unwrap();
        assert!(unpacked[0].shiny);
        assert_eq!(unpacked[0].level, 50);
    }

    #[test]
    fn pack_tera_type() {
        let mut set = sample_set();
        set.tera_type = Some("Fire".to_string());
        let packed = pack(&[set]);
        let unpacked = unpack(&packed).unwrap();
        assert_eq!(unpacked[0].tera_type.as_deref(), Some("Fire"));
    }

    #[test]
    fn pack_non_default_ivs() {
        let mut set = sample_set();
        set.ivs.atk = 0;
        set.ivs.spe = 0;
        let packed = pack(&[set]);
        let unpacked = unpack(&packed).unwrap();
        assert_eq!(unpacked[0].ivs.atk, 0);
        assert_eq!(unpacked[0].ivs.spe, 0);
        assert_eq!(unpacked[0].ivs.hp, 31);
    }

    #[test]
    fn import_with_ivs() {
        let text = "Garchomp @ Life Orb\n\
                     Ability: Rough Skin\n\
                     EVs: 252 Atk / 4 SpD / 252 Spe\n\
                     Jolly Nature\n\
                     IVs: 0 Atk\n\
                     - Earthquake\n";
        let team = import(text).unwrap();
        assert_eq!(team[0].ivs.atk, 0);
        assert_eq!(team[0].ivs.hp, 31);
    }

    #[test]
    fn import_frustration_sets_happiness_zero() {
        let text = "Garchomp @ Life Orb\n\
                     Ability: Rough Skin\n\
                     - Frustration\n";
        let team = import(text).unwrap();
        assert_eq!(team[0].happiness, 0);
    }

    #[test]
    fn pack_happiness() {
        let mut set = sample_set();
        set.happiness = 0;
        let packed = pack(&[set]);
        let unpacked = unpack(&packed).unwrap();
        assert_eq!(unpacked[0].happiness, 0);
    }
}

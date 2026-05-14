use crate::dex::moves::{MoveData, SecondaryEffect};
use crate::stats::BoostsTable;

pub(crate) fn boost_delta_from(old: BoostsTable, new: BoostsTable) -> BoostsTable {
    BoostsTable {
        atk: new.atk - old.atk,
        def: new.def - old.def,
        spa: new.spa - old.spa,
        spd: new.spd - old.spd,
        spe: new.spe - old.spe,
        accuracy: new.accuracy - old.accuracy,
        evasion: new.evasion - old.evasion,
    }
}

pub(crate) fn collect_move_secondaries(
    move_data: &MoveData,
    sheer_force_active: bool,
) -> Vec<&SecondaryEffect> {
    let mut secondaries: Vec<&SecondaryEffect> = Vec::with_capacity(4);
    if sheer_force_active {
        return secondaries;
    }
    if let Some(ss) = &move_data.secondaries {
        for s in ss {
            secondaries.push(s);
        }
    }
    if secondaries.is_empty() {
        if let Some(s) = &move_data.secondary {
            secondaries.push(s);
        }
    }
    secondaries
}

fn secondary_is_pure_target_boost(sec: &SecondaryEffect) -> bool {
    sec.boosts.is_some()
        && sec.status.is_none()
        && sec.volatile_status.is_none()
        && sec.side_condition.is_none()
        && sec.slot_condition.is_none()
        && sec.pseudo_weather.is_none()
        && sec.terrain.is_none()
        && sec.weather.is_none()
        && sec.self_effect.is_none()
}

pub(crate) fn secondary_is_deferred_after_spread(sec: &SecondaryEffect) -> bool {
    secondary_is_pure_target_boost(sec)
        || (sec.status.is_some()
            && sec.boosts.is_none()
            && sec.volatile_status.is_none()
            && sec.side_condition.is_none()
            && sec.slot_condition.is_none()
            && sec.pseudo_weather.is_none()
            && sec.terrain.is_none()
            && sec.weather.is_none()
            && sec.self_effect.is_none())
}

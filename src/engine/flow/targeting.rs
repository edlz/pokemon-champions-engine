use super::*;

/// Sorts redirect handlers by redirect priority, then speed, then
/// active-slot order as the stable fallback.
pub fn redirect_target(
    battle: &Battle,
    source: PokemonHandle,
    intended: PokemonHandle,
    move_type: PokemonType,
    move_data: &crate::dex::moves::MoveData,
) -> PokemonHandle {
    redirect_target_with_effect(battle, source, intended, move_type, move_data).0
}

pub(crate) fn redirect_target_with_effect(
    battle: &Battle,
    source: PokemonHandle,
    intended: PokemonHandle,
    move_type: PokemonType,
    move_data: &crate::dex::moves::MoveData,
) -> (PokemonHandle, bool) {
    if !matches!(
        move_data.target,
        MoveTarget::Normal | MoveTarget::AdjacentFoe | MoveTarget::Any | MoveTarget::RandomNormal
    ) {
        return (intended, false);
    }

    let user = battle.get_pokemon(source);
    if move_data.tracks_target || matches!(user.ability.as_str(), "stalwart" | "propellertail") {
        return (intended, false);
    }

    let opp_side = 1 - source.side;
    #[derive(Clone, Copy)]
    struct RedirectCandidate {
        handle: PokemonHandle,
        priority: i32,
        speed: u32,
        order: usize,
    }

    fn prefer_redirect_candidate(
        current: Option<RedirectCandidate>,
        candidate: RedirectCandidate,
        trick_room: bool,
    ) -> RedirectCandidate {
        let Some(current) = current else {
            return candidate;
        };
        let candidate_wins_speed = if trick_room {
            candidate.speed < current.speed
        } else {
            candidate.speed > current.speed
        };
        if candidate.priority > current.priority
            || (candidate.priority == current.priority && candidate_wins_speed)
            || (candidate.priority == current.priority
                && candidate.speed == current.speed
                && candidate.order < current.order)
        {
            candidate
        } else {
            current
        }
    }

    let mut best: Option<RedirectCandidate> = None;
    let trick_room = trick_room_applies_for_order(battle);

    let ability_redirect = match move_type {
        PokemonType::Electric => Some("lightningrod"),
        PokemonType::Water => Some("stormdrain"),
        _ => None,
    };
    if let Some(ab) = ability_redirect {
        for (side_idx, side) in battle.sides.iter().enumerate() {
            for (slot_order, slot_opt) in side.active.iter().enumerate() {
                let Some(idx) = slot_opt else {
                    continue;
                };
                let handle = PokemonHandle::new(side_idx, *idx);
                if handle == source {
                    continue;
                }
                let p = &side.pokemon[*idx];
                if !p.fainted && p.ability.as_str() == ab {
                    best = Some(prefer_redirect_candidate(
                        best,
                        RedirectCandidate {
                            handle,
                            priority: 0,
                            speed: effective_speed_with_field(battle, p, side_idx),
                            order: side_idx * 2 + slot_order,
                        },
                        trick_room,
                    ));
                }
            }
        }
    }

    let follow_me_ids: [(&Id, i32); 3] = [
        (&*ID_FOLLOWME, 1),
        (&*ID_RAGEPOWDER, 1),
        (&*ID_SPOTLIGHT, 2),
    ];
    for (order, slot_opt) in battle.sides[opp_side].active.iter().enumerate() {
        let Some(idx) = slot_opt else {
            continue;
        };
        let p = &battle.sides[opp_side].pokemon[*idx];
        if p.fainted {
            continue;
        }
        for (vol_id, priority) in &follow_me_ids {
            if p.has_volatile(vol_id) {
                // Rage Powder: powder-immune via Grass / Overcoat / Safety Goggles.
                let is_rage_powder = vol_id.as_str() == "ragepowder";
                if is_rage_powder {
                    let immune = user.types.contains(&PokemonType::Grass)
                        || user.ability.as_str() == "overcoat"
                        || user.item.as_str() == "safetygoggles";
                    if immune {
                        continue;
                    }
                }
                let handle = PokemonHandle::new(opp_side, *idx);
                best = Some(prefer_redirect_candidate(
                    best,
                    RedirectCandidate {
                        handle,
                        priority: *priority,
                        speed: effective_speed_with_field(battle, p, opp_side),
                        order,
                    },
                    trick_room,
                ));
            }
        }
    }

    best.map(|candidate| (candidate.handle, true))
        .unwrap_or((intended, false))
}

/// Multi-target hit outcomes, applying a 0.75x spread modifier when
/// 2+ targets are present.
pub fn generate_multi_target_hit_outcomes(
    battle: &mut Battle,
    source: PokemonHandle,
    targets: &[PokemonHandle],
    move_id: &Id,
    config: &BranchConfig,
) -> Vec<StateInstructions> {
    generate_multi_target_hit_outcomes_with_gem_tracking(
        battle,
        source,
        targets,
        move_id,
        config,
        None,
        true,
    )
}


use super::config::BranchConfig;
use crate::dex::moves::MoveData;
use crate::pokemon::PokemonHandle;

#[derive(Clone, Copy)]
pub(crate) struct MoveExecutionContext<'a> {
    pub source: PokemonHandle,
    pub move_data: &'a MoveData,
    pub target_loc: i8,
    pub config: &'a BranchConfig,
}

impl<'a> MoveExecutionContext<'a> {
    pub fn new(
        source: PokemonHandle,
        move_data: &'a MoveData,
        target_loc: i8,
        config: &'a BranchConfig,
    ) -> Self {
        Self {
            source,
            move_data,
            target_loc,
            config,
        }
    }
}

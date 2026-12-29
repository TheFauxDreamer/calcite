
use crate::aether;
use crate::betterend;
use crate::context::{Context, Logged};
use crate::definition::{ModdedJigsaw, StructureDef, StructureKind};
use crate::generate::Stub;
use crate::jigsaw::{Aliases, JigsawStart, add_pieces};
use crate::legacy::end_city::end_city;
use crate::legacy::fortress::fortress;
use crate::legacy::mansion::woodland_mansion;
use crate::legacy::mineshaft::mineshaft;
use crate::legacy::monument::ocean_monument;
use crate::legacy::ruined_portal::ruined_portal;
use crate::legacy::stronghold::stronghold;
use crate::legacy::scattered_templates::{ocean_ruin, shipwreck};
use crate::legacy::simple::{DESERT_PYRAMID, JUNGLE_TEMPLE, buried_treasure, igloo, nether_fossil_pieces, single_piece, swamp_hut};
use crate::definition::HeightDef;
use calcite_random::RandomSource;

pub fn find_generation_point<'g>(def: &'static StructureDef, ctx: &mut Context) -> Option<Stub<'g>> {
    match &def.kind {
        StructureKind::BuriedTreasure => buried_treasure(ctx),
        StructureKind::DesertPyramid => single_piece(ctx, DESERT_PYRAMID),
        StructureKind::JungleTemple => single_piece(ctx, JUNGLE_TEMPLE),
        StructureKind::SwampHut => swamp_hut(ctx),
        StructureKind::Igloo => igloo(ctx),
        StructureKind::Shipwreck { beached } => shipwreck(ctx, *beached),
        StructureKind::OceanRuin { warm, large_probability, cluster_probability } => {
            ocean_ruin(ctx, *warm, *large_probability, *cluster_probability)
        }
        StructureKind::RuinedPortal { setups } => ruined_portal(ctx, setups),
        StructureKind::NetherFossil { height } => nether_fossil(ctx, height),
        StructureKind::Mineshaft { mesa } => mineshaft(ctx, *mesa),
        StructureKind::Fortress => fortress(ctx),
        StructureKind::Stronghold => stronghold(ctx),
        StructureKind::OceanMonument => ocean_monument(ctx),
        StructureKind::EndCity => end_city(ctx),
        StructureKind::WoodlandMansion => woodland_mansion(ctx),
        StructureKind::BetterEnd(structure) => betterend::find_generation_point(*structure, ctx),
        StructureKind::Aether(structure) => aether::find_generation_point(structure, ctx),
        StructureKind::Jigsaw(jigsaw) => {
            let height = ctx.dimension.sample_height(&jigsaw.start_height, &mut ctx.random);
            let position = [ctx.min_block_x(), height, ctx.min_block_z()];
            if jigsaw.modded == Some(ModdedJigsaw::Citadel) && !citadel_clear(ctx, position) {
                return None;
            }
            let aliases = match Aliases::new(jigsaw.pool_aliases, position, ctx.seed) {
                Ok(aliases) => aliases,
                Err(exception) => {
                    ctx.logs.push(Logged::Thrown(exception));
                    return None;
                }
            };
            add_pieces(ctx, JigsawStart::from(jigsaw), position, aliases).ok()
        }
    }
}

/// Friends & Foes' `CitadelStructure.extraSpawningChecks`: the terrain is air or fluid every 5 blocks up to 53 above
/// the start, in columns 8 blocks apart up to 16 away. As in 5.0.9, which asks `NoiseColumn.isSolid`: a base column
/// holds only air, fluids and solid ground (`null`, on which 5.0.8 threw).
fn citadel_clear(ctx: &Context, [x, y, z]: [i32; 3]) -> bool {
    const REACH: i32 = 16;
    const SPACING: usize = 8;
    const HEIGHT: i32 = 53;
    const STEP: usize = 5;
    (-REACH..=REACH).step_by(SPACING).all(|dx| {
        (-REACH..=REACH).step_by(SPACING).all(|dz| {
            let column = ctx.dimension.base_column(x + dx, z + dz);
            (0..=HEIGHT).step_by(STEP).all(|dy| column.block(y + dy).is_some_and(|state| state.is_air() || !state.fluid().is_empty()))
        })
    })
}

fn nether_fossil<'g>(ctx: &mut Context, height: &HeightDef) -> Option<Stub<'g>> {
    let block_x = ctx.min_block_x() + ctx.random.next_int_bounded(16);
    let block_z = ctx.min_block_z() + ctx.random.next_int_bounded(16);
    let sea_level = ctx.dimension.sea_level();
    let mut y = ctx.dimension.sample_height(height, &mut ctx.random);
    let column = ctx.dimension.base_column(block_x, block_z);
    while y > sea_level {
        y -= 1;
        if column.is_empty(y + 1) && column.is_solid(y) {
            break;
        }
    }
    if y <= sea_level {
        return None;
    }
    let position = [block_x, y, block_z];
    Some(Stub::new(position, move |ctx| nether_fossil_pieces(ctx, position)))
}

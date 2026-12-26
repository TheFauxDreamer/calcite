use calcite_data::tags;
use calcite_java::format_fixed;
use calcite_java::mth::floor;
use calcite_nbt::Tag;
use calcite_random::{LegacyRandom, RandomSource, unique_seed};

use super::super::text::Text;
use super::super::{Game, Listener};
use super::arguments::{boolean, entity, float, integer, position};
use super::message::{CommandError, failure, failure_owned, string};
use super::super::entities::{Arriving, Crossing};
use super::{Ctx, Executor, Target};
use crate::game::play::Relatives;
use crate::world::World;

const CENTER: &str = "center";
const SPREAD_DISTANCE: &str = "spreadDistance";
const MAX_RANGE: &str = "maxRange";
const MAX_HEIGHT: &str = "maxHeight";
const RESPECT_TEAMS: &str = "respectTeams";
const TARGETS: &str = "targets";
const MAX_ITERATIONS: i32 = 10_000;
const DECIMALS: usize = 2;
const BLOCKS: &str = "minecraft:block";
const TELEPORTABLE: &str = "minecraft:entities_can_teleport_to";
const BLOCK_CENTER: f64 = 0.5;

pub const EXECUTORS: &[(&str, Executor)] = &[
    ("spreadplayers center spreadDistance maxRange respectTeams targets", |game, context| {
        let dimension = game.shared.world.levels[context.source.level].dimension_type;
        spread(game, context, dimension.min_y + dimension.height)
    }),
    ("spreadplayers center spreadDistance maxRange under maxHeight respectTeams targets", |game, context| {
        spread(game, context, integer(context, MAX_HEIGHT))
    }),
];

#[derive(Clone, Copy, Default)]
struct Spot {
    x: f64,
    z: f64,
}

struct Area {
    min: [f64; 2],
    max: [f64; 2],
}

impl Spot {
    fn dist(self, other: Spot) -> f64 {
        let (dx, dz) = (self.x - other.x, self.z - other.z);
        (dx * dx + dz * dz).sqrt()
    }

    fn length(self) -> f64 {
        (self.x * self.x + self.z * self.z).sqrt()
    }

    fn randomize(&mut self, random: &mut LegacyRandom, area: &Area) {
        self.x = next_double(random, area.min[0], area.max[0]);
        self.z = next_double(random, area.min[1], area.max[1]);
    }

    fn clamp(&mut self, area: &Area) -> bool {
        let mut changed = false;
        for (value, axis) in [(&mut self.x, 0), (&mut self.z, 1)] {
            if *value < area.min[axis] {
                *value = area.min[axis];
                changed = true;
            } else if *value > area.max[axis] {
                *value = area.max[axis];
                changed = true;
            }
        }
        changed
    }

    fn spawn_y(self, world: &mut World, level: usize, max_height: i32) -> i32 {
        let min_y = world.levels[level].dimension_type.min_y;
        let (x, z) = (floor(self.x), floor(self.z));
        let mut air = |y: i32| world.block_state_loading(level, [x, y, z]).is_air();
        let mut y = max_height + 1;
        let mut air_two_above = air(y);
        y -= 1;
        let mut air_one_above = air(y);
        while y > min_y {
            y -= 1;
            let current = air(y);
            if !current && air_one_above && air_two_above {
                return y + 1;
            }
            air_two_above = air_one_above;
            air_one_above = current;
        }
        max_height + 1
    }

    fn is_safe(self, world: &mut World, level: usize, max_height: i32) -> bool {
        let y = self.spawn_y(world, level, max_height) - 1;
        let state = world.block_state_loading(level, [floor(self.x), y, floor(self.z)]);
        let teleportable = tags()
            .get(BLOCKS, TELEPORTABLE)
            .is_some_and(|blocks| blocks.contains(&u32::from(state.block().id())));
        y < max_height && !state.is_liquid_block() && teleportable
    }
}

fn next_double(random: &mut LegacyRandom, min: f64, max: f64) -> f64 {
    if min >= max { min } else { random.next_double() * (max - min) + min }
}

fn spread(game: &mut Game, context: &Ctx, max_height: i32) -> Result<i32, CommandError> {
    let source = &context.source;
    let [x, _, z] = position(context, CENTER).position(source);
    let center = [x as f32, z as f32];
    let spread_distance = f64::from(float(context, SPREAD_DISTANCE));
    let max_range = float(context, MAX_RANGE);
    let respect_teams = boolean(context, RESPECT_TEAMS);
    let targets = game.get_entities(entity(context, TARGETS), source)?;
    let level = source.level;
    let min_y = game.shared.world.levels[level].dimension_type.min_y;
    if max_height < min_y {
        return Err(failure("commands.spreadplayers.failed.invalid.height", vec![Tag::Int(max_height), Tag::Int(min_y)]));
    }
    let mut random = LegacyRandom::new(unique_seed());
    let area = Area {
        min: [f64::from(center[0] - max_range), f64::from(center[1] - max_range)],
        max: [f64::from(center[0] + max_range), f64::from(center[1] + max_range)],
    };
    let groups = if respect_teams { team_count(game, &targets) } else { targets.len() };
    let mut spots: Vec<Spot> = (0..groups)
        .map(|_| {
            let mut spot = Spot::default();
            spot.randomize(&mut random, &area);
            spot
        })
        .collect();
    let world = &mut game.shared.world;
    spread_spots(&mut spots, spread_distance, &mut random, &area, |spot| spot.is_safe(world, level, max_height)).map_err(
        |min_distance| {
            let form = if respect_teams { "teams" } else { "entities" };
            failure_owned(
                format!("commands.spreadplayers.failed.{form}"),
                vec![
                    Tag::Int(spots.len() as i32),
                    Tag::Float(center[0]),
                    Tag::Float(center[1]),
                    string(&format_fixed(min_distance, DECIMALS)),
                ],
            )
        },
    )?;
    let distance = place(game, level, &targets, &spots, (max_height, respect_teams));
    let form = if respect_teams { "teams" } else { "entities" };
    let arguments = vec![
        Tag::Int(spots.len() as i32),
        Tag::Float(center[0]),
        Tag::Float(center[1]),
        string(&format_fixed(distance, DECIMALS)),
    ];
    game.send_success(
        source,
        || Text::translatable(&format!("commands.spreadplayers.success.{form}"), arguments).into_tag(),
        true,
    );
    Ok(spots.len() as i32)
}

fn team_of(game: &Game, target: Target) -> Option<String> {
    let player = game.player(target.player()?)?;
    game.scoreboard.team_of(&player.profile.name).map(|team| team.name.clone())
}

fn team_count(game: &Game, targets: &[Target]) -> usize {
    let mut teams: Vec<Option<String>> = Vec::new();
    for &target in targets {
        let team = team_of(game, target);
        if !teams.contains(&team) {
            teams.push(team);
        }
    }
    teams.len()
}

fn spread_spots(
    spots: &mut [Spot],
    spread_distance: f64,
    random: &mut LegacyRandom,
    area: &Area,
    mut safe: impl FnMut(Spot) -> bool,
) -> Result<(), f64> {
    let mut collisions = true;
    let mut min_distance = f64::from(f32::MAX);
    let mut iteration = 0;
    while iteration < MAX_ITERATIONS && collisions {
        collisions = false;
        min_distance = f64::from(f32::MAX);
        for index in 0..spots.len() {
            let spot = spots[index];
            let mut neighbours = 0;
            let mut average = Spot::default();
            for (other, &neighbour) in spots.iter().enumerate() {
                if index == other {
                    continue;
                }
                let dist = spot.dist(neighbour);
                min_distance = dist.min(min_distance);
                if dist < spread_distance {
                    neighbours += 1;
                    average.x += neighbour.x - spot.x;
                    average.z += neighbour.z - spot.z;
                }
            }
            if neighbours > 0 {
                average.x /= f64::from(neighbours);
                average.z /= f64::from(neighbours);
                let length = average.length();
                if length > 0.0 {
                    average.x /= length;
                    average.z /= length;
                    spots[index].x -= average.x;
                    spots[index].z -= average.z;
                } else {
                    spots[index].randomize(random, area);
                }
                collisions = true;
            }
            if spots[index].clamp(area) {
                collisions = true;
            }
        }
        if !collisions {
            for spot in spots.iter_mut() {
                if !safe(*spot) {
                    spot.randomize(random, area);
                    collisions = true;
                }
            }
        }
        iteration += 1;
    }
    if min_distance == f64::from(f32::MAX) {
        min_distance = 0.0;
    }
    if iteration >= MAX_ITERATIONS { Err(min_distance) } else { Ok(()) }
}

fn place(game: &mut Game, level: usize, targets: &[Target], spots: &[Spot], (max_height, respect_teams): (i32, bool)) -> f64 {
    let mut total = 0.0;
    let mut next = 0;
    let mut teams: Vec<(Option<String>, usize)> = Vec::new();
    for &target in targets {
        let index = if respect_teams {
            let team = team_of(game, target);
            match teams.iter().find(|(known, _)| *known == team) {
                Some(&(_, index)) => index,
                None => {
                    teams.push((team, next));
                    next += 1;
                    next - 1
                }
            }
        } else {
            next += 1;
            next - 1
        };
        let spot = spots[index];
        let Some((from, rotation)) = game.view(target).map(|view| (view.level(), view.rotation())) else {
            continue;
        };
        let y = spot.spawn_y(&mut game.shared.world, level, max_height);
        let destination = [f64::from(floor(spot.x)) + BLOCK_CENTER, f64::from(y), f64::from(floor(spot.z)) + BLOCK_CENTER];
        if let Target::Player(id) = target {
            if game.player(id).is_some_and(|player| player.is_sleeping()) {
                game.wake_up(id, true);
            }
            game.set_camera(id, None);
        }
        match target {
            Target::Player(id) if game.player(id).is_some_and(|player| player.is_removed()) => {}
            Target::Player(id) if from != level => {
                game.teleport_player_across(id, level, (destination, rotation, Relatives::NONE));
            }
            Target::Entity(_, id) if from != level => {
                let crossing = Crossing { level, position: destination, rotation, relatives: Relatives::NONE, arriving: Arriving::Command, delta: None };
                game.move_entity_across(from, id, &crossing);
            }
            Target::Player(id) => {
                game.remove_player_vehicle(id);
                let shared = &game.shared;
                if let Some(peer) = game.peers.get_mut(&id)
                    && let Listener::Play(player) = &mut peer.listener
                {
                    player.teleport_to(shared, &peer.commands, destination, rotation);
                    let (entity, placed) = (player.entity_id(), player.position());
                    game.entities[level].move_player(entity, placed);
                }
                game.flush_signals(id);
            }
            Target::Entity(_, id) => game.teleport_entity(level, id, destination, rotation, Relatives::NONE),
        }
        let closest = spots
            .iter()
            .enumerate()
            .filter(|&(other, _)| other != index)
            .fold(f64::MAX, |closest, (_, other)| spot.dist(*other).min(closest));
        total += closest;
    }
    if targets.len() < 2 { 0.0 } else { total / targets.len() as f64 }
}

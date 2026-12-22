//! The egg-laying search Friends & Foes' crab and penguin share (`CrabLocateBurrowSpotTask.findBurrowSpots`,
//! `PenguinLocateEggSpotTask.findEggSpots`).

/// The order the search tries each offset: 0, then 1, -1, 2, -2..., up to `limit`.
fn alternating(limit: i32) -> impl Iterator<Item = i32> {
    std::iter::successors(Some(0), |&step| Some(if step > 0 { -step } else { 1 - step })).take_while(move |&step| step <= limit)
}

/// Every spot within `search` blocks of `origin`, one below each offset, that `accessible` takes, in Java's order: each
/// height in turn, then ring by ring outwards, alternating sides.
pub fn spots_around(origin: [i32; 3], search: i32, mut accessible: impl FnMut([i32; 3]) -> bool) -> Vec<[i32; 3]> {
    let mut spots = Vec::new();
    for y in alternating(search) {
        for radius in 0..search {
            for x in alternating(radius) {
                let first = if x < radius && x > -radius { radius } else { 0 };
                let mut z = first;
                while z <= radius {
                    let spot = [origin[0] + x, origin[1] + y - 1, origin[2] + z];
                    let distance: i64 = (0..3).map(|axis| i64::from(spot[axis] - origin[axis]).pow(2)).sum();
                    if distance < i64::from(search * search) && accessible(spot) {
                        spots.push(spot);
                    }
                    z = if z > 0 { -z } else { 1 - z };
                }
            }
        }
    }
    spots
}

/// `BlockPos.closerToCenterThan`.
pub fn closer_to_center(block: [i32; 3], position: [f64; 3], distance: f64) -> bool {
    let squared: f64 = (0..3).map(|axis| (f64::from(block[axis]) + 0.5 - position[axis]).powi(2)).sum();
    squared < distance * distance
}

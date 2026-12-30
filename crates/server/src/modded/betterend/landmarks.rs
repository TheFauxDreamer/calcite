//! `data/betterend.nbt` of a world: how high its pillars and its exit portal stand (WunderLib's `WorldConfig`).

use std::io;
use std::path::{Path, PathBuf};

use calcite_nbt::{Accounter, Compound, Tag};
use calcite_world::read_nbt_file;
use calcite_worldgen::feature::{Landmark, load_landmarks};

use super::config::VERSION;
use super::world_config;

const NAME: &str = "betterend";
const PILLARS: &str = "pillars";
const PORTAL: &str = "portal";

pub fn load(world_data: &Path) {
    if !super::present() {
        return;
    }
    let saved = match read_nbt_file(&world_config::file(world_data, NAME), Accounter::unlimited()) {
        Ok(saved) => saved,
        Err(error) => {
            crate::log::error(&format!("World data loading failed: {error}"));
            None
        }
    };
    let mut root = saved.unwrap_or_else(world_config::fresh);
    let known = landmarks(&root);
    let world_data: PathBuf = world_data.to_owned();
    load_landmarks(known, Box::new(move |landmark| {
        note(&mut root, landmark);
        if let Err(error) = save(&world_data, &mut root) {
            crate::log::error(&format!("World data saving failed: {error}"));
        }
    }));
}

fn landmarks(root: &Compound) -> Vec<Landmark> {
    let mut found = Vec::new();
    if let Some(Tag::IntArray(position)) = root.get(PORTAL)
        && let &[x, y, z] = position.as_slice()
    {
        found.push(Landmark::Portal([x, y, z]));
    }
    for (name, ground) in root.compound(PILLARS).into_iter().flat_map(|pillars| pillars.iter()) {
        let Some((x, z)) = name.split_once('_').and_then(|(x, z)| Some((x.parse().ok()?, z.parse().ok()?))) else {
            continue;
        };
        found.push(Landmark::Pillar { x, z, ground: ground.int_value().unwrap_or(0) });
    }
    found
}

fn note(root: &mut Compound, landmark: Landmark) {
    match landmark {
        Landmark::Portal(position) => {
            root.insert(PORTAL.to_owned(), Tag::IntArray(position.to_vec()));
        }
        Landmark::Pillar { x, z, ground } => {
            let mut pillars = root.compound(PILLARS).cloned().unwrap_or_default();
            pillars.insert(format!("{x}_{z}"), Tag::Int(ground));
            root.insert(PILLARS.to_owned(), Tag::Compound(pillars));
        }
    }
}

fn save(world_data: &Path, root: &mut Compound) -> io::Result<()> {
    root.insert("modify_version".to_owned(), Tag::String(VERSION.to_owned()));
    world_config::write(world_data, NAME, root)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn landmarks_come_back_from_the_file() {
        let mut root = world_config::fresh();
        let all = [Landmark::Portal([0, 61, 0]), Landmark::Pillar { x: -13, z: 39, ground: 57 }, Landmark::Pillar { x: 42, z: 0, ground: 0 }];
        for landmark in all {
            note(&mut root, landmark);
        }
        let found = landmarks(&root);
        assert_eq!(found.len(), all.len());
        assert!(all.iter().all(|landmark| found.contains(landmark)));
    }
}

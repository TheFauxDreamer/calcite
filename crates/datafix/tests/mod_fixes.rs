//! The fixes a mod adds to vanilla's DataFixers (`calcite_datafix::mods`), on in this test binary only: the schemas and
//! fixes are put together once, so the mods go on before anything is upgraded.

use calcite_datafix::schema::Ty;
use calcite_datafix::{CURRENT, mods, upgrade_typed};
use calcite_nbt::{Compound, Tag};

fn parsed(text: &str) -> Compound {
    let mut reader = calcite_brigadier::StringReader::new(text);
    match calcite_snbt::parse::<calcite_snbt::Problem>(&mut reader) {
        Ok(Tag::Compound(compound)) => compound,
        _ => panic!("not a compound: {text}"),
    }
}

fn entity(structure: &Compound) -> &Compound {
    match structure.list("entities").and_then(|entities| entities.first()) {
        Some(Tag::Compound(entity)) => entity.compound("nbt").expect("the entity keeps its data"),
        _ => panic!("no entity in {structure:?}"),
    }
}

/// Friends & Foes' `V1460Mixin` makes its mobs known to the fixes for every entity, so a structure template saved by
/// 1.19.2 gets its attributes renamed and its spawn bonus keyed by name; `DataFixersMixin` turns its copper golem into
/// vanilla's.
#[test]
fn friends_and_foes_entities_are_upgraded() {
    assert!(mods::enable(vec![mods::Mod::FriendsAndFoes]));
    let moobloom = parsed(
        r#"{DataVersion:3120,size:[1,1,1],palette:[],blocks:[],entities:[{pos:[0.5d,0.0d,0.5d],blockPos:[0,0,0],nbt:{id:"friendsandfoes:moobloom",Attributes:[{Base:0.20000000298023224d,Name:"minecraft:generic.movement_speed"},{Base:16.0d,Modifiers:[{Amount:-0.03292290965244993d,Name:"Random spawn bonus",Operation:1,UUID:[I;-1623644240,-1616625281,-1088469594,519114932]}],Name:"minecraft:generic.follow_range"}]}}]}"#,
    );
    let upgraded = upgrade_typed(Ty::Structure, moobloom, 500, CURRENT);
    let nbt = entity(&upgraded);
    assert!(nbt.get("Attributes").is_none(), "{nbt:?}");
    let text = format!("{:?}", nbt.get("attributes"));
    assert!(text.contains("minecraft:movement_speed"), "{text}");
    assert!(text.contains("minecraft:random_spawn_bonus"), "{text}");

    let golem = parsed(
        r#"{DataVersion:4400,size:[1,1,1],palette:[],blocks:[],entities:[{pos:[0.5d,0.0d,0.5d],blockPos:[0,0,0],nbt:{id:"friendsandfoes:copper_golem",OxidationLevel:2,IsWaxed:1b}}]}"#,
    );
    let upgraded = upgrade_typed(Ty::Structure, golem, 500, CURRENT);
    let nbt = entity(&upgraded);
    assert_eq!(nbt.string("id"), Some("minecraft:copper_golem"));
    assert_eq!(nbt.string("weather_state"), Some("weathered"));
    assert_eq!(nbt.get("next_weather_age"), Some(&Tag::Int(-2)));
}

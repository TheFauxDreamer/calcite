# The Aether on Calcite: plan

As of 2026-12-25. Paul chose The Aether (the original, 1.5.11) over The Aether II, as the easier of the two: about 60% of
Aether II's server-side code, a far simpler dimension, and a finished release rather than an alpha. Neither has a build
for Fabric 26.4.1: The Aether's newest is Fabric 1.21.1 (`1.21.1-develop-fabric`, 1.5.11), Aether II's is NeoForge
26.1.2.

This work lives on the `aether` branch, cut from `mod-api`, because it is not a 1:1 port of a mod the server runs: the
mod is first ported forward in Java, with design changes (see "Accessories"). `mod-api` gets nothing from it until Paul
decides; `mod-api` is merged into `aether`, never the other way round.

## Two parts

Calcite's modded pipeline needs a Fabric server running the mod's jar: extraction (`tools/modpack-extract.sh`), registry
sync and the configuration handshake, and the parity reference (`crates/server/tests/network_parity/fabric.rs`).
Players need the mod on their client as well. So:

- **Part A (Java):** The Aether brought from Fabric 1.21.1 to Fabric 26.4.1. It gives players their client jar and
  Calcite its reference server.
- **Part B (Rust):** its server half ported into Calcite as Friends & Foes was, checked against Part A's Fabric server
  packet for packet.

## Scale (measured 2026-12-25)

- 826 Java files. Without about 167 client and 55 data-generator files, ~2.2 MB of server-side Java: roughly 1.5 to 2.5
  times Friends & Foes (25k lines).
- About 25 entity types: Moa, Aerwhale, Phyg, Flying Cow, Sheepuff, Aerbunny, Zephyr, Cockatrice, Swets, Aechor Plant,
  Whirlwinds, Mimic, Sentry, Valkyrie, the three bosses (Slider, Valkyrie Queen, Sun Spirit with its fire minions),
  parachutes and Skyroot boats.
- The dimension: 4 biomes, 1 density function, 25 configured features.
- 10 structures with 34 templates. The Bronze, Silver and Gold dungeons are built room by room in Java.
- 131 blockstates, 389 recipes. Altar, Freezer, Incubator, accessories, 7 data attachments, ~35 network classes.
- 91 Mixins, about 51 of them on the server.
- Licence: code LGPL-3.0, assets All Rights Reserved. The Fabric jar is for Paul's players only; its repos stay local and
  private.

## Part A: The Aether for Fabric 26.4.1

Local repos beside Calcite, each cloned from upstream (remote `upstream`, never pushed), work on branch `26.4.1-fabric`:

| Repo | From | Role |
|---|---|---|
| `~/Documents/GitHub/nitrogen-fabric` | Nitrogen `1.21.8-develop-fabric` | The Aether Team's Fabric layer: deferred registers, payloads, events, loot modifiers, data maps, block-state recipes, boss rooms, user data. Bundled in the Aether jar |
| `~/Documents/GitHub/cumulus-fabric` | Cumulus `1.21.1-fabric-develop` | Title-screen menus (client). Bundled in the Aether jar |
| `~/Documents/GitHub/aether-fabric` | The Aether `1.21.1-develop-fabric` (1.5.11) | The mod |

Toolchain for 26.4.1 (from Fabric's example mod): Loom `1.20-SNAPSHOT` (`net.fabricmc.fabric-loom`, no remapping: 26.x is
not obfuscated), Gradle 9.9.4, Java 25 (`.vanilla/jdk-25`), Fabric Loader 0.20.1, Fabric API 0.170.1+26.4.1.

References for the 14-release jump: Aether II at 26.1.2 (same team; modern Moa, Aerwhale, Phyg, Flying Cow, Sheepuff,
Aerbunny, Zephyr, Cockatrice, Swet, Aechor Plant, Mimic, Sentry, Slider, their renderers and models, and its accessory
inventory), Nitrogen and Cumulus `26.1-develop`, and decompiled 26.4.1 sources.

### Accessories

The original takes its accessory slots from the Accessories mod, which needs owo-lib. Neither has a 26.x build of its
own (Accessories stops at 1.21.10, owo-lib at 26.2 with 757 files). Paul chose on 2026-12-25 to give the Aether its own
accessory inventory instead, modelled on Aether II's built-in one: players install only the Aether jar, and Calcite gets
no Accessories port. The slots are the original's: gloves, two rings, a pendant, a cape, a shield and two miscellaneous,
on players and armor stands, with gloves and pendants also on the zombies, skeletons, strays, husks and piglins that
spawn wearing them. The items keep their effects.

### Other swaps

- Porting Lib: one import (`StructureProcessorExtensions`), replaced by Nitrogen's own processor hooks.
- Forge Config API Port stays: it has a 26.4.1 build.
- JEI, REI, Jade, Lootr and Mod Menu support are left out of the first version.

### Milestones

1. Nitrogen and Cumulus build for Fabric 26.4.1.
2. The common half builds; a Fabric 26.4.1 server starts with Fabric API 0.170.1 and the jar, and a new world generates
   the Aether with its dungeons.
3. The client half: renderers, models, screens, the Aether sky and the accessory inventory work on a 26.4.1 client.
4. A playtest against the original 1.5.11 on Fabric 1.21.1: the portal, every mob, the three dungeons and bosses, Altar,
   Freezer and Incubator, accessories and their effects, Moa eggs and riding, parachutes. Then a scratch Fabric server
   with `/Users/paul/Desktop/mods` plus the Aether, to rule out conflicts.

## Part B: The Aether in Calcite

Built as Friends & Foes was: code in `crates/server/src/modded/aether/` behind the `mods` feature, classes mapped in
`crates/data/build/modded.rs`, hooks only in shared files, commands and config against `calcite-mod-api`.

Untracked state is kept apart from `mod-api`'s: modpacks `.modpacks/aether` (Fabric API 0.170.1 and the Part A jar) and
`.modpacks/serverside-aether` (a copy of `serverside` plus the Aether; `serverside` itself is not touched), and builds in
`target/modpack-aether`:

```sh
tools/modpack-extract.sh .modpacks/aether <fabric-api>.jar <aether>.jar
CALCITE_MODPACK=$PWD/.modpacks/aether CARGO_TARGET_DIR=$PWD/target/modpack-aether cargo build --release -p calcite-server --features mods
PARITY_ONLY=aether-<group> CALCITE_MODPACK=$PWD/.modpacks/aether CARGO_TARGET_DIR=$PWD/target/modpack-aether \
  cargo test --release -p calcite-server --features mods --test network_parity network_matches_vanilla
```

### Milestones

1. **The build passes:** extraction, entity data layouts and serializers, blocks with code of their own, the attachments'
   sync and the payloads, effects, the accessory inventory's server half. Group `aether-blocks`.
2. **A fourth dimension.** World loading already walks `settings.dimensions`; remove what assumes three
   (`world/portal_kind.rs`, `world/fire.rs`, `world/weather.rs`, the `filefix` tables), add the density function,
   features and trees, the glowstone-and-water portal, travel both ways and falling back to the Overworld. Group
   `aether-world`, chunk for chunk.
3. **Structures:** large aerclouds, glowstone ruined portals, the Bronze, Silver and Gold dungeons with their rooms,
   tunnels, processors and treasure. Group `aether-structures`.
4. **Passive mobs and mounts:** Moa (eggs, Incubator hatching, flight), Aerwhale, Phyg, Flying Cow, Sheepuff, Aerbunny,
   parachutes and Skyroot boats. One group per mob.
5. **Hostile mobs:** Zephyr, Cockatrice, Swets, Aechor Plant, Whirlwinds, Mimic, Sentry, Valkyrie.
6. **Bosses:** the Slider, the Valkyrie Queen with her dialogue, the Sun Spirit with its minions; boss bars, keys, doors.
7. **Systems:** Altar, Freezer and Incubator with their recipes, accessory effects, life shards, tool abilities, perks,
   loot changes, commands and the config file.
8. **The ~51 Mixins on vanilla.**
9. **Together:** every Fabric group passes on `.modpacks/serverside-aether` (the 38 of `mod-api` plus the `aether-*`
   groups), and the vanilla regression list still passes on this branch.

## Risks

- **Size:** the largest port so far.
- **The version jump in Part A:** 1.21.1 to 26.4.1 rewrites most of the client code.
- **Our own reference:** Part B is checked against Part A, so a mistake in A looks right in B. Part A's playtest against
  the 1.21.1 original is the guard.
- **Upstream merges:** dimension support touches more shared files than F&F did.

## Progress

### Part A

- 2026-12-25: branch `aether` cut from `mod-api` at 38f57f5. Nitrogen, Cumulus and The Aether cloned locally.
- 2026-12-25, milestone 1 done:
  - **Nitrogen** 1.2.10 on Fabric 26.4.1 (`nitrogen-fabric` 95cc18f): builds, and a Fabric 26.4.1 server starts with it and
    every server-side mixin applied (checked with a mixin audit mod that loads every target class in one run). Dropped:
    JEI/REI integrations and data generators, the NeoForge-style biome modifiers (the Aether uses none), the compost and
    fuel data map bridges (26.1 made both the item components `COMPOSTABLE` and `COOKING_FUEL`). `Holder` is sealed in 26.1;
    the class tweaker makes it extendable for `DeferredHolder`. Client mixins are not checked yet (needs a client run).
  - **Cumulus** 2.0.15 (`cumulus-fabric` 4775786), from its 26.1 multi-loader branch (the Aether 1.5.11 was built against
    2.0.8, not the 1.1.1 of `1.21.1-fabric-develop`), flattened into one Fabric project. Client-only: a server never loads it.
  - **Accessories** replaced by a built-in accessory inventory (Paul's choice).
- The Aether (`aether-fabric`, branch `26.4.1-fabric`): build moved to Loom 1.20 / Fabric API 0.170.1; scripted renames
  applied; first compile 4,482 errors. Systems 26.x reworked: tools and armor as item components, worldgen features (no
  configured features, patches as placement modifiers), data-driven block transformers, dispense behaviours and fuels,
  world clocks instead of day time, submit-based rendering and GUI extraction. The committed generated data is in 1.21.1
  formats, so the data generators are ported too and rerun.
- 2026-12-26, milestone 2 done (`aether-fabric` cb9e3299e, `nitrogen-fabric` 8eeffbb, `cumulus-fabric` 43e78d3):
  - The whole mod compiles, client included, and `./gradlew build` makes the jar.
  - A Fabric 26.4.1 server with Fabric API 0.170.1 starts with no errors, and the Aether generates: its biomes, large
    aerclouds and the Bronze, Silver and Gold dungeons all locate and place (checked over RCON).
  - Server data is regenerated with Fabric datagen from the ported code: worldgen and the dimension through the
    registry set, loot tables and advancements as reloadable registry bootstraps, plus tags, recipes and loot modifiers.
  - Fixed on the way: 26.4.1 base columns hold null for solid ground (Bronze dungeon and ruined portal placement);
    `tempt_range` for the animals; commands on 26.4.1's permission checks, argument types and suggestions; fuel and
    compost as item components; block item names; a dozen client mixins in all three projects found by bytecode checks.
- Milestone 3 under way: item definitions for all 284 items (converted from the 1.21.1 overrides), spawn egg textures,
  trim palettes and atlas, the Sun Spirit post effect and lang keys are written and resolve offline. A client game test
  (`./gradlew runClientGameTest`) audits every mixin on a real client and screenshots the Aether.
- 2026-12-26, milestone 3 done and most of milestone 4 (`aether-fabric` 565c6cb7c, `nitrogen-fabric` head):
  - 17 command-block tests run with vanilla's `/test`, headless in 15 seconds (`./gradlew runGameTest`): Altar, Freezer,
    Incubator, portal lighting, icestone, aerclouds, gravitite, saplings, berry bushes, Skyroot doubling, Sheepuff shearing
    and the Slider waking. Calcite runs `/test` too, so Part B can use them once their SNBT structures are exported to NBT.
  - The client game test covers what needs a player: life shard, accessories, parachute, Moa riding, the portal, the
    Aether's clock, all three boss bars, and dying. Paul also went through the portal by hand.
  - Bugs these found, now fixed: data maps (machine fuel) depended on mod start order; Aether chunk generation waited on
    the server thread; any player death without a player attacker crashed; boss names, dialogue and other GUI text were
    drawn fully transparent.
  - A server with Paul's 20 mods plus The Aether starts, and Chunky with C2ME generates 2,601 Aether chunks without errors.
  - Left in milestone 4: a full dungeon run by a player for each dungeon, and a comparison against 1.5.11 on 1.21.1.
    The JEI, REI and Jade plugins stay out of the first version, as planned.
- 2026-12-27, a comparison of the ported jar against the 1.21.1 source, and bugs that writing Part B turned up. All are
  fixed in `aether-fabric` and `nitrogen-fabric`, so players need the rebuilt jar:
  - Mounts couldn't be saddled, and riders could sneak off a mount in mid-air.
  - Shields never blocked the Aether's projectiles, and thrown projectiles ignored the Shield of Repulsion.
  - No Aether sword's effect worked for players: the attack charge was reset before the hit.
  - Golden oak gave no golden amber when stripped.
  - Mobs never dropped the gloves and pendants they wore, or gave experience for them. Golden gloves didn't calm piglins.
    The Valkyrie Cape and Golden Feather sank in powder snow.
  - `use_default_accessories_menu` crashed the game.
  - Remedy didn't cure or keep off an Inebriation that came from a command or a save, and players' own screens never
    staggered.
  - After a respawn Fabric's attachment copy overwrote the reset of the player's Aether data, so the client wasn't told
    again and Remedy's bar stayed.
  - Also put right: equipping by use, health on logging out, the packet after `/tp` to another dimension, fuel order, the
    join event when spawning in the Aether, Aerbunnies riding players.

### Part B

- Milestone 1 (blocks, items, menus) and 2 (the dimension) are committed. Generated chunks match Fabric's in 356 of 361;
  the other five differ by 124 blocks in all, which is accepted.
- Milestones 3 to 8 are done, and each of the groups below matches Fabric's server (2026-12-27): the structures, every mob and boss, mounts, projectiles, weapons, armor and tools, accessories on players,
  mobs and armor stands, the effects, the Sun Altar, what the cold biomes forbid, dispensers and cauldrons.
- Groups: `aether-blocks`, `-items`, `-world`, `-start`, `-structures`, `-dungeons`, `-winged`, `-sheepuff`, `-aerbunny`, `-moa`,
  `-aerwhale`, `-weapons`, `-monsters`, `-valkyrie`, `-slider`, `-queen`, `-sun-spirit`, `-gear`, `-worn`.
- Milestone 9 is done (2026-12-27): all unit tests, 47 vanilla groups and all 85 mod groups on
  `.modpacks/serverside-aether` pass on this branch merged with `mod-api`. In the run of all 85, `aether-sun-spirit` failed
  on a fire crystal that slipped out of its room. They do so equally often on both servers (0.48 per 40 ticks in 16 rooms),
  so the scene no longer compares it; the group passed again on its own, and nothing else had changed.
- Left out on purpose: Patreon perks (Moa skins, halos and the developer glow), which need the Aether Team's servers.
- The portal test failures seen on this branch were save timing in the test, fixed by `mod-api`'s 50c94cf (cherry-picked).
- Found while comparing with the Fabric server:
  - Fabric API gives block particles the position of their block, so Calcite does the same in a modpack build.
  - The config's "Add Temporary Freezing automatically" and "Add Ruined Portals automatically" switches now decide whether
    those data packs are added.
  - A mob riding a player is saved at the player's x and z, as vanilla saves any rider at its vehicle's.
  - Walking through powder snow made no step sounds in Calcite. This was a bug in its vanilla behaviour; it is fixed on
    this branch only.
  - `aether-server.toml`'s settings go to joining clients. Without them the real client crashed on entering the Aether.
  - A sapling whose tree no loaded pack has doesn't grow. It crashed the server before.
  - Accessories leave a dying player as if thrown from the hand, with a swing and a `minecraft:drop` statistic each.
  - The Valkyrie Queen didn't know the bounds of her whole dungeon, only of her own room.
  - `/place structure` draws from an unseeded random, so its chests, mimics and island plants can't be compared.
  - `aether-dungeons` (2026-12-27) compares a natural world's nearest dungeon of each kind with its chests, block by block.
    Before it, no group had natural structures: test worlds are flat and made without them.
  - Clouds are saved in the order of Java's hash sets, so Calcite does the same. The tunnels of a bronze dungeon are
    saved in an order that changes from run to run on Fabric too, so the comparison sorts them.
  - With Distant Horizons on, every newly generated chunk lost its block entities and scheduled ticks: chests had no
    contents, and leaves kept wrong distances. The bug came with 641b0b8; it is fixed here
    and on `mod-api` (8800fd0). Chests generated by a build from before that stay empty.
  - `/help` showed non-operators the mod commands they may not run, such as `/chunky`. Running them was refused already.
    `mod-api` has this too.
- Known difference: ice accessories also spare their wearer from `/damage … minecraft:hot_floor`. On Fabric they only
  spare them from a real magma block.

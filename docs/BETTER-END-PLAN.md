# Better End on Calcite: plan

**Status (2026-12-27): saved for later at Paul's request. Not started: no branch, downloads or code exist yet.**

When picking this up:

1. Check whether newer 26.4 builds of Better End, BCLib, World Weaver and WunderLib are out (Modrinth: `betterend`,
   `bclib`, `worldweaver`, `wunderlib`), and whether the server is still on Minecraft 26.4.1. Pin one matching set.
2. Check whether `aether` has reached `mod-api`. If so, cut `better-end` from `mod-api` instead.
3. Bring this file onto the new branch if it isn't there, and start milestone 1.

The jar is `~/Downloads/better-end-26.401.4-fabric.jar`. It can be downloaded again from Modrinth if it is gone.

## Context

Paul has `better-end-26.401.4-fabric.jar` in Downloads and asked how much work it is to add compared with the Aether.
Nothing is started. If approved, the goal is a full port of its server half, checked against Fabric as the Aether was.

**Verdict:** less work in total than the Aether, because the Java half falls away. The Rust half is larger, roughly
1.2 to 1.5 times the Aether's (a judgement from the figures below, not a measurement).

| | The Aether | Better End |
|---|---|---|
| Java port to 26.4.1 | Needed: 3 repos, about 26 hours elapsed | None: the jar supports 26.4.1 (marked beta) |
| Libraries to reproduce | Nitrogen (ours) | BCLib, World Weaver, WunderLib: 4.4 MB of non-client source, only partly needed |
| The mod's non-client source | 2.4 MB | 2.4 MB (26.3 branch) |
| Blockstate files | 132 | 796, mostly wood, stone and metal sets that share behaviour |
| Mobs | about 25, with 3 bosses | 6, no new boss |
| Biomes | 5 | 28 |
| Placed features | 27 | 140 |
| Structures | 5 types, 3 of them room-by-room dungeons | 39: 25 jigsaw (data-driven), 14 with their own code |
| Recipes | 386 | 879, with infusion, alloying and BCLib smithing types |
| Dimension | Its own, new | Replaces the vanilla End's terrain and biome layout |
| Mixins to reproduce | about 51 | 25, plus up to about 80 in the libraries |

**Time:** the Aether took about 51 hours elapsed from plan to matching groups (Java 26, Rust 24), with other ports
running alongside. On that pace Better End is about 30 to 36 hours elapsed. World generation is the main uncertainty.

## Approach

- New branch `better-end`, cut from `aether`, not `mod-api`: it needs the Aether's tooling (own tree growers in the
  extraction, modded features and structures), which `mod-api` doesn't have yet.
- Own state: `.modpacks/better-end`, `CARGO_TARGET_DIR=target/modpack-better-end`, parity groups `betterend-*`.
- Reference: a Fabric 26.4.1 server with the mod and its libraries at 26.401.4, all on Modrinth. The public source stops
  at `release/26.3`, so read that and decompile the 26.4 jars for the differences.
- Port only the library code Better End reaches on a running server, not the libraries' whole API.

## Milestones (a commit and a short update at each)

1. **Reference and scope.** Download the three libraries, start the Fabric server, extract the modpack. List the library
   code and mixins actually reached. Go/no-go: revise the estimate here.
2. **The build passes; blocks.** The block families, then the ~100 classes of their own (pedestals, vents, crops, vines).
3. **The End's terrain and biomes.** World Weaver's End biome source and hex/square biome maps, the island density and
   OpenSimplex noise, surface rules, cave biomes, 3 carvers. Compared chunk by chunk. **Highest risk.**
4. **Features.** Trees, bushes, lakes, geysers, crystals, stalactites, cave decoration.
5. **Structures.** The 14 coded ones (mountains, lakes, bridges, caves, eternal portal), then jigsaw villages and the rest.
6. **Mobs.** Cubozoa, Dragonfly, End Fish, End Slime, Shadow Walker, Silk Moth, with spawning.
7. **Systems.** Infusion and Eternal rituals, portals, End Stone Smelter, anvils and hammers, respawn obelisk, armour and
   elytra, enchantments, End trader, guidebook, commands, config, BCLib furniture.
8. **Changes to vanilla.** Dragon fight, pillars, exit portal, chorus plants, End cities, Endermen, library mixins.
9. **Together.** Every Fabric group on `.modpacks/serverside-better-end` (the Aether's pack plus these jars).

## Files

- New: `crates/server/src/modded/betterend/`, `crates/worldgen/src/feature/betterend/`, `crates/structures/src/betterend/`,
  `crates/server/src/game/entities/mob/betterend/`, `crates/server/tests/network_parity/betterend*.rs`.
- One-line hooks: `crates/worldgen/src/biome.rs` (`BiomeSource::TheEnd`), `crates/worldgen/src/terrain.rs`,
  `crates/worldgen/src/carver/mod.rs`, `crates/server/src/world/dragon_fight.rs`, `crates/data/build/modded.rs`.
- Reuse: `tools/modpack-extract.sh`, the Aether's feature, processor and structure modules as patterns, the recipe sync in
  `crates/server/src/modded/recipe_sync.rs`, and the parity harness's `fabric.rs`.
- Progress goes in this file.

## Risks

- **Paul's existing End.** New chunks use different terrain, so expect hard borders beside explored ones. How the mod treats
  an existing world is not checked yet; milestone 1 tests it on a copy. Keeping or resetting the End is Paul's decision
  before the switch, not before the work.
- **Beta mod.** All its 26.4 builds are betas, so an update may change the reference mid-port. Pin 26.401.4.
- **Overlap.** BCLib and World Weaver touch recipes, loot, anvils and registries that every other mod shares.
- **Clients.** Friends need four more jars, about 104 MB.

## Verification

- `PARITY_ONLY=betterend-<group>` with `CALCITE_MODPACK=$PWD/.modpacks/better-end`, `--features mods`, test
  `network_parity`; a fresh TMPDIR for each run.
- Generated End chunks compared block by block with Fabric's, over several seeds and distances.
- All existing Fabric groups, the unit tests and the vanilla regression groups still pass.
- A real client with the four jars joins, crosses the End, and completes a ritual and the dragon fight.

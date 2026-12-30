# Better End on Calcite: plan

**Status (2026-12-29): started at Paul's request on branch `better-end`, cut from `mod-api` (which has the Aether now). All nine
milestones are done; see "Progress" at the end.** The work is in its own worktree, `~/Documents/GitHub/calcite-better-end`, with its own
`.vanilla` and `.modpacks`. 26.401.4 is still the newest matching set of the four mods.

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

- Branch `better-end`, cut from `mod-api` at 5689c7d.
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
  an existing world is under "Progress", milestone 1. The Nether stays vanilla (Paul's decision, below). Keeping or resetting the End is Paul's decision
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

## Progress

### Milestone 1: reference and scope (2026-12-28)

- **Reference server.** Fabric 26.4.1 starts with Fabric API 0.170.1 and the four jars, and the extraction completes into
  `.modpacks/better-end`. It also starts together with the 18 jars of `.modpacks/serverside-aether`: Better End and Aether biomes
  are both found by `/locate`. That is a start-up check only, not a test of the mods playing together.
- **Existing worlds are converted**, tried on a throwaway vanilla world, not on Paul's. At the first start World Weaver finds no settings
  of its own (`data/wover-generator.nbt`), takes the preset `wover:normal`, and logs "Enforcing Correct Generator" for the End **and
  the Nether**. BCLib's region repair ran too and rewrote 0 chunks and 0 files.
- **The Nether stays vanilla** (Paul's decision, 2026-12-28), which differs from the mod on Fabric. The change to it comes from World
  Weaver, which Better End needs, not from Better End: its preset `wover:normal` also gives the Nether a biome layout of its own
  (`wover:nether_biome_source`: hex map, biomes stacked vertically), made for its sister mod BetterNether. Better End itself adds
  nothing to the Nether. So Calcite leaves out that biome source and never converts the Nether of an existing world.
- **The parity reference** gets the same through a data pack with a world preset of its own: `wover:normal` with vanilla's Nether.
  Tried on the Fabric server with seed 12345: three Nether biomes are at the same x and z as on Fabric without the mod, and the End
  is still Better End's.
- **New worlds** need `level-type=wover:normal`. With a vanilla preset the mod leaves its End terrain, cave biomes and structures
  off, and only its biomes appear. The parity harness uses the preset above.
- **Tooling:** the extraction and the build carry packs registered through Fabric API (Better End offers four, all off by default),
  attributes without a range, saplings without a vanilla tree grower, and blocks that refuse or swallow water.
- **Libraries reached:** World Weaver's feature, biome, surface, structure and generator parts, by Better End itself. Its story system
  (1.4 MB, the largest part) and portal builder are not used by it, bar one file for the look of portals. Their Mixins are still to be
  checked. WunderLib's block sets and block behaviour are used throughout.
- **Size of Better End's own server code**, decompiled and without imports: 1.4 MB. Largest: features 264 KB, blocks 262 KB,
  registration 200 KB, structures 153 KB, biomes 87 KB, entities 72 KB.
- **The estimate stands** at roughly 30 to 36 hours elapsed. No system of Better End's was added or dropped.

### Milestone 2: blocks (2026-12-28)

- **All block families and the classes with code of their own**: placing, surviving, growing, ageing, bone meal, breaking, drops,
  tools, pedestals, flower pots, pallidium, silk moth hives and nests, umbrella clusters, the respawn obelisk, menger sponges, anvils,
  furnaces, and what plants and ice do to who touches them.
- **BCLib's furniture** came forward from milestone 7: chairs, bar stools and taburets each have a hidden seat (`bclib:chair`), which
  players use and mobs that walk into it take.
- **WunderLib's join check.** While a player joins, the server and the game compare their WunderLib block and item definitions, and
  a player whose game has others, or cannot answer, is turned away with the mod's own message. The definitions are extracted from
  the Fabric server (`fabric/wunder_definitions.txt`).
- **Done early**, as the server would not start without them: World Weaver's world generation types are read, the libraries' alloying,
  anvil and infusion recipes are read and synced, mobs have their spawn rules. The End still generates as vanilla's until milestone 3.
- **Recipes a mod adds with code** (Better End's three potion mixes, through WunderLib) are extracted as files into the lowest mod pack.
- **Compared with Fabric**: `betterend-placing`, `-2` and `-3` place every block item in five ways and then take its support away;
  `betterend-blocks` uses the blocks with code of their own.
- **Left out**: World Weaver's `/wover` command. It is for that library's story system, which Better End does not use. Also BCLib's
  `/bclib`, a developers' tool for server owners (Paul's decision, 2026-12-29). The parity harness leaves both out of the command
  list and of `/help`.
- **Nothing to port**: the hydrothermal vent's block entity only acts on clients.
- **For milestone 7**: the eternal pedestal's active state and its ritual, infusion rituals, End portals, the guidebook, and what
  uses the alloying and anvil recipes. For milestone 8: the libraries' own changes to vanilla.

### Milestone 3: the End's terrain and biomes (2026-12-28)

- **By default the End keeps vanilla's terrain shape.** World Weaver's End settings have `generator_version: vanilla` and
  `map_type: hex`: biomes are laid out on a hex map, with surfaces, carvers and cave biomes of their own, over vanilla's islands.
  The mod's own floating islands (`generator_version: paulevs`) and the square map (`map_type: square`) come with a changed setting.
  All of these are ported.
- **Which End a world has.** World Weaver keeps the generators of a world in `data/wover-generator.nbt`. A saved world without that
  file gets the mod's End at its first start, and its Nether and overworld are left alone. A new world gets the mod's End with
  `level-type=wover:normal`; with a vanilla preset it keeps vanilla's End, with the mod's biomes among vanilla's (Fabric API's way).
- **Biome tags and biome modifications** are applied as the world starts: the End's biomes join the highlands' tag, and World Weaver's
  modification files give vanilla's End biomes Better End's ores and cave coat. The features themselves come with milestone 4.
- **Settings:** `config/betterend/generator.json` is read and completed as the mod does. A data pack's `wover/config/biome_config.json`
  can keep biomes out of the End; a change to it counts from the next start (Fabric also applies it on `/reload`).
- **Compared with Fabric**, 2304 chunks each, with the decoration taken out so that every block has to match: `betterend-end` and
  `-2` (a world from before the mod, two seeds), `betterend-islands` (floating islands, square map), `betterend-vanilla-end` (an End
  that stays vanilla's) and `betterend-new-world` (a world the servers make themselves).
- **Differences left:** another dimension that uses the settings `minecraft:end` would get the floating islands too on Fabric. In a
  modification file, `in_dimension` goes by the biome tags instead of by the dimension's own generator. No file of the mod uses it.

### Milestone 4: trees, lakes, plants and terrain features (2026-12-28)

- **Every feature of the mod is in**, with the libraries' way of building shapes: the ten kinds of trees and giant mushrooms, bushes,
  plants on the ground, on walls, on logs, in water and hanging in caves, lakes, sulphur springs, geysers, vents, crystals, ice stars,
  spires, arches, pillars, islands, stalactites, ore layers, and the moss that cave biomes coat their caves with.
- **Growing uses the same code:** bone meal and time turn saplings, seeds and small mushrooms into what the features place.
- **Compared with Fabric, block for block:**
  - `betterend-placed`: each feature on its own, placed by command on dry ground, in a cave and in a lake. Nothing may differ.
  - `betterend-growing`: every sapling, seed, crop and small mushroom, fed with bone meal by dispensers. Nothing may differ.
  - `betterend-features`: 2448 chunks of the End as the servers generate it, with one in twelve of the features kept.
- **What may differ in a generated world:** where features of two neighbouring chunks meet, the result depends on which chunk is
  decorated first, and neither server fixes that. Fabric differs from itself there too, from one run to the next. `betterend-features`
  therefore lets one chunk in fifty differ. In `betterend-placed`, where nothing meets, nothing may differ.
  With every feature kept (`PARITY_KEPT=1`) about 330 chunks differ from Fabric, and two runs of Fabric differ from each other in as
  many (24 runs compared), so that setting always fails the limit.
- **A fault in the Rust compiler to know about:** with optimisation on, rustc 1.100.1 works out `a + (0.0 / 0.0) * c` as `a` where it
  should be NaN, if it can see the zeroes. Better End leans on that NaN (a glowshroom whose stem has a single segment builds nothing),
  so `spline.rs` writes the NaN out.

### Milestone 5: structures (2026-12-29)

- **Every structure of the mod is in**: mountains, painted mountains, big lakes, sulphuric caves, ice stars, giant glowshrooms, small
  islands, the bridge, the portal ruins, the village, and the ruins, logs, cabins and houses of the biomes. `/place structure` and
  `/locate structure` know them, and a world saved by the mod on Fabric keeps its half-built ones.
- **End cities stand where they do with the mod.** It draws once more per city, which moves all of them, and the setting
  `end_city_fail_chance` in `config/betterend/generator.json` makes them rarer.
- **Villagers of the End village** get the mod's own look (`betterend:end`), which a library picks by biome tag.
- **Compared with Fabric:**
  - `betterend-place-structures`: every structure tried by command once in each of five areas, where they build over each other.
    25 of the 38 find a place there; the others are refused by both servers. Nothing may differ, down to the seeds of the chests.
  - `betterend-structures`: 2448 chunks of a generated End with the structures closer together: 522 of them, with each of the
    38 kinds at least once, and End cities. Also the answer of `/locate` for each kind.
- **What may differ in a generated world:** where the portal ruins and the sulphuric caves go over a chunk's edge, the result depends
  on which chunk comes first. Fabric differs from itself there too. The test lets up to 12 chunks differ for that, and only at these two.
- **Found and fixed on the way, for every world:** `/place structure` at the edge of loaded land could stop the server, as a feature
  asked for the biome of a chunk that was not loaded. The shulkers of End cities now face any way, as in vanilla, not always south.
- **Faults of the mod that Calcite does not have:** Fabric hangs if two of the mod's old templates load at the same moment while it
  generates land (`Recursive update`, then the watchdog ends the server). Fabric's `/place structure` of an ice star that reaches
  below the world stops halfway; Calcite places it. A big shape placed by command over a container makes Fabric load the chunk in
  the middle of the world.
- **Not needed:** World Weaver's changes to structures only matter for a kind of village part (`wover:sdf`) that Better End has none of.
  Two kinds of pieces that this version never makes (`CavePiece`, `NBTPiece`) load and build if an old world has them.
- **For milestone 7:** the end stone smelter's block entity does not save its progress yet, and the comparison leaves that out.

### Milestone 6: mobs (2026-12-29)

- **All six mobs are in**: End slimes, dragonflies, silk moths, shadow walkers, end fish and cubozoa. They spawn, move, fight, make
  sounds, breed, drop and save as the mod's do.
- **What sets each apart:** End slimes and both water mobs take their look from the biome; end fish and cubozoa come in 16 sizes and
  go into buckets; a cubozoa stings whoever touches it; a shadow walker's hit blinds; silk moths let themselves be tempted, bred and
  led, fly home to their nest or hive and fill it with silk, and come out of it again.
- **Compared with Fabric**, with every mob's luck following its id, so each movement, sound and drop has to be the same:
  - `betterend-mobs-slimes`: three sizes at a player, an iron golem and in water, splitting, and eggs in five biomes.
  - `betterend-mobs-fliers`: dragonflies and moths about and high up, moths on their way home, tempted, bred and led, and a nest and
    a hive that let them out.
  - `betterend-mobs-walkers`: shadow walkers about and at a player.
  - `betterend-mobs-fish`: a shoal in water and on land, buckets, stings, and eggs in two biomes.
  - `betterend-mobs-drops`: what each leaves by hand, with Looting 1 and 3, with Fire Aspect, in fire and by no one's hand.
- **What may differ:** if a player has hurt a moth or a slime and something else kills it, its drop is drawn after its experience and
  not before. The chances are the same. A player whom a mob touches also loses hunger one tick later, which was so before.
- **As in the mod:** a fish let go from its bucket is a new one of another size and look, since the mod never reads back what it wrote
  on the bucket.
- **Found and fixed on the way, for every world:** a mob whose size was changed (the `scale` attribute) took it on in the middle of
  its tick, before it moved, and not at the end.
- **A fault of the mod that Calcite does not have:** Fabric stops if a moth's hive is taken away while it is right in front of it.

### Milestone 7: systems (2026-12-29)

- **Rituals:** infusion on the nine pedestals, with its particles, its recipes and what happens when it is disturbed; the eternal
  ritual, which lights an End portal, builds the other end and puts it out again when a crystal or a piece of the frame goes.
- **End portals:** players, animals and items go through and back, to the levels `config/betterend/portals.json` names.
- **Stations:** the End stone smelter by hand and by hoppers, hammering on anvils of every level, the mod's anvils wearing down, the
  potion mixes, crafting tables that stay open from afar, and the mod's bookshelves and chests beside an enchanting table.
- **Gear:** crystalite armour, both elytra, hammers that push and resonate, blindness resistance, End Veil, the guidebook.
- **The rest:** waking at a respawn obelisk, where players arrive in the End (the platform setting), the End trader's trades and
  workplace, `/be locate_portal`, `locate_portal_frame` and `tpnext`.
- **Compared with Fabric:** `betterend-infusion`, `betterend-stations` and `betterend-gear` match completely. In `betterend-portal`
  every packet matched; the End around its pillars followed with milestone 8.
- **What may differ:**
  - A filled pedestal or End stone smelter destroyed by a wither or `/setblock ... destroy` drops its contents twice in the mod. Here
    it drops them once.
  - A pedestal of the ring replaced without a player breaking it leaves the mod's ritual stuck until the chunk is loaded again. Here
    it goes on.
  - `/be tpnext` prints a made-up address behind the biome's name, where Java prints one that is different every time.
- **Found and fixed on the way, for every world:** an item taken with a shift from an anvil, a smithing table or a grindstone unlocks
  its recipes before the station's sound, as in vanilla, and not after.
- **For milestone 8:** the pillars, the exit portal and the dragon fight, and the libraries' changes to vanilla.

### Milestone 8: the End itself and the libraries' changes to vanilla (2026-12-29)

- **The dragon's island:** the mod's pillars with their crystals, its exit portal, the first dragon, and bringing the dragon back with
  four crystals, which rebuilds the pillars.
- **A spawn point of the End's own:** `entity.spawn` in `config/betterend/generator.json` (off by default). Players arriving through a
  portal, and players and animals leaving by the exit portal, come out there.
- **Bone meal** spreads the End's grounds, moss on obsidian and dragon bone, and nylium, grows water plants on a pond's bed, and grows
  saplings at once in creative.
- **Chorus** grows on End stones and chorus nylium, in the mod's shape.
- **Water** freezes to emerald ice in the mod's cold biomes.
- **Pistons** can't push what the mod calls immobile.
- **Shears:** whatever a data pack puts in `c:tools/shear` works on sheep, mooshrooms, snow golems, pumpkins, beehives and tripwire,
  and takes whole the plants that only shears take whole. A bogged still needs vanilla's shears, as on Fabric.
- **Compared with Fabric:** `betterend-dragon`, `betterend-ground` and `betterend-spawn`, and `betterend-portal` now with the End around
  it. The scenes check that things really happened (that water froze, that chorus grew), not only that both servers agree.
- **What the comparisons leave out:**
  - Which pillar gets which crystal's entity number, and which blocks of rebuilt pillars are crying obsidian, are chance.
  - Fabric loses the light of the empty sky over a tall pillar when its chunk is loaded again; Calcite keeps it.
  - Where the pillars are built again, Fabric sometimes keeps full sky light in and under their solid blocks. Calcite darkens them.
  - These scenes run in an End without plants, because Fabric decorates neighbouring chunks in an order that changes from run to run.
- **Not ported, because nothing in this pack uses it** (only another mod or a data pack could): the tags `wunder:nether_pframe`,
  `wunder:merging_speleothems` and `wunder:spawns_colorful_sheep`; blocks mobs fear, cushion patterns, mounted lanterns, fluids that
  behave like water, items set up when they are made, and clearing out old points of interest. The chorus flower's changed look with
  `change_chorus_plant` off is left out too.

### Milestone 9: together (2026-12-29)

- **`mod-api` is merged in**, with Sit and its fixes.
- **The combined pack:** `.modpacks/serverside-better-end`, the jars of `serverside-sit` with Better End's four.
- **Compared with Fabric on that pack:** all 120 groups of all the mods. 108 matched in the first run. The other 12 have matched
  since, once the comparisons allowed for what follows; none of them needed a change to the server.
  - The libraries' commands `/wover` and `/bclib`, which aren't ported, and what the libraries log when data is loaded again.
  - The mod's first advancement, "BetterEnd", is for being anywhere, and comes back up to a second after it is taken away.
  - Fabric's stale light in the rebuilt pillars (milestone 8).
  - `betterend-gear` differed once, in how a pushed mob drifted, and matched both times after.
- **Also passed:** the unit tests on both builds, and 46 of the vanilla groups.
- **A real client** (26.4.1, with the pack's mods) joined, saw the dragon come and die, visited 26 biomes of the End, 21 of them the
  mod's, and met the six mobs, some gear and blocks, an eternal portal and `/reload`. It logged no error about the mod. Its window
  couldn't be captured, so how things look was not checked.
- **Still to try by hand in the game,** because clicks can't be scripted there: an infusion, the eternal ritual, and bringing the
  dragon back with four crystals. Scripted players do all three in the comparisons.
- **For players:** they need Better End, BCLib, World Weaver and WunderLib. The first start shows a welcome screen that waits for a
  click before the game joins a server.

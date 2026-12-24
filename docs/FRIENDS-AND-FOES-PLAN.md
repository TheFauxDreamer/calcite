# Friends & Foes on Calcite: plan

As of 2026-12-22. Friends & Foes 5.0.8 with Beekeeper Hut 3.0.5 and Flowery Mooblooms 3.0.4, as on the server. Paul
chose to go ahead with F&F's code inside the server crate (see "Where the code has to live").

Since 2026-12-23 the reference is Friends & Foes 5.0.9 (`.modpacks/fnf`), the newest for 26.4.1. Its only change from
5.0.8 is the citadel's ground check, which 5.0.8 gets wrong on 26.4.1 by throwing on solid ground (`NoiseColumn` holds
solid as `null`); Calcite's port already checked it as 5.0.9 does. The server should run 5.0.9.

## The scale

The mod's server side is about 25,000 lines of Java across 338 classes. A third of that is per-mob animation tables
that the server also steps. For comparison, the Copper Rails pilot was 12 classes.

| Kind | What |
|---|---|
| Mobs (12 entity types) | barnacle, crab, glare, iceologer and its ice chunk, illusioner, mauler, moobloom, penguin, rascal, tuff golem, wildfire |
| Blocks (28), items (50) | copper buttons that oxidise, crab and penguin eggs, beehives for every wood, totems, the wildfire crown, spawn eggs |
| Registries | an entity data serializer (`entity_pose`), beehive POI types, the beekeeper profession and trades, effects `reach`, `glide` and `penguins_glide` with six potions, three advancement criteria, a mob category, the `moobloom_variants` data registry |
| AI | brains with 9 activities, 21 memories and 7 sensors |
| World | four structures (citadel, iceologer cabin, illusioner shack and training grounds) and the Beekeeper Hut, each with entity and processor rules in Java |
| Mixins on vanilla (44) | bees pollinate mooblooms, blazes, chickens, rabbits, zombie horse traps, lightning rods, carved pumpkins, mannequins, raids and patrols (illusioners and iceologers join), villager hostiles and goals, tempt goals, totems on players, snowballs, boats, the stronghold library, natural spawning, structure entity placement |

## Where the code has to live

The ports so far are mods against `calcite-mod-api`. That works for server logic, not for mobs:

- `calcite-server` is a binary crate, so a mod crate cannot reach its internals.
- A Calcite mob is a variant of `MobKind`, built on the server's own navigation, goal selectors, brains, physics and
  combat (about 50,000 lines for the vanilla mobs). An F&F mob needs all of that.

Wrapping all of that in the mod API would roughly double the work and keep changing as upstream does. The plan therefore
puts F&F's content inside the server crate, kept apart:

- `crates/server/src/game/modded/friendsandfoes/`, compiled only with the `mods` feature, holds the mobs, blocks,
  effects, structure processors and Mixin equivalents.
- Shared files get hook points only: one `MobKind::Modded` variant that dispatches to the module, and calls at the
  sites the Mixins change. This breaks the "one-line hooks" rule more often than the ports so far did, so merges with
  upstream will cost more.
- Server logic with no game internals (config, commands) can still go in `mods/friendsandfoes` against the API.

## What the modpack build already does

`.modpacks/fnf` (Fabric API with the three jars) extracts cleanly. The build then stops, on purpose, wherever F&F
needs code that is not ported yet:

1. `friendsandfoes:reach` overrides `shouldApplyEffectTickThisTick`, and the other effects override more.
2. The entity data layouts: the extractor cannot instantiate F&F's entities (`InstantiationException` on the abstract
   `Monster`), so it learns nothing of their synched data.
3. `friendsandfoes:crab_egg` takes `onPlace` from `CrabEggBlock`, and other blocks have code of their own too.

The build now reads registries outside the `minecraft` namespace, such as Fabric API's `tracked_data_handler`. These
come with F&F's serializer. The registry sync, data packs, recipes, loot tables, tags, structures and English text
already come over as they did for Copper Rails.

## Milestones

Each mob is checked against the modpack's Fabric server with its own parity group, as the small ports were.

1. **The build passes.**
   - Entity data layouts from the live Fabric server.
   - The custom serializer and Fabric's tracked data sync.
   - The three effects.
   - Blocks with code of their own.
   - A Fabric client with F&F joins, sees F&F's blocks and items, and can craft and place them.
2. **Worldgen.** The structures and the Beekeeper Hut generate as on Fabric (processors and entity placement), and so
   do natural spawns with the custom mob category. The world's files must match Fabric's chunk for chunk.
3. **Passive mobs.** Moobloom with variants, and bees pollinating it, then crab, penguin, glare, rascal, tuff golem and
   barnacle. Each comes with its brain, eggs, drops and interactions.
4. **Hostile mobs.**
   - Mauler, wildfire (shield, barrage, summoned blazes), iceologer (ice chunk) and illusioner.
   - Raids and patrols, with F&F's raider types.
5. **The other Mixins.**
   - The beekeeper villager, POIs and trades.
   - Totems.
   - Zombie horse traps.
   - Lightning rods and copper buttons.
   - Mannequins, the stronghold library, tempt goals.
6. **Together.** F&F joins `.modpacks/serverside`, and every group passes with the whole server's mods.

## Risks

- **Size.** This is many times the work of all the small ports together. The mobs are the bulk, and each is checked
  movement packet by movement packet.
- **Upstream merges.** F&F's code sits in the server crate, and its hooks sit in files upstream changes often.
- **Randomness.** Mobs draw from the world's random sources. Parity needs the same draws in the same order, as Calcite
  already does for vanilla mobs.
- **Licence.** Friends & Foes and both add-ons are CC-BY-NC-ND-4.0, which forbids sharing adapted versions. The port
  is for Paul's server only: keep it off public branches.

## Progress

### Milestone 1: the build runs, and F&F's own blocks work (done 2026-12-22)

`.modpacks/fnf` builds, the server starts on it, and a Fabric client with F&F joins. The `friendsandfoes-blocks` parity
group matches the Fabric server: crab eggs placed on their burrow blocks and elsewhere, stacked and broken; a penguin egg
cracking on its scheduled ticks; copper buttons pressed, waxed with honeycomb in either hand, unwaxed and scraped.

What it took:

- **Extraction:**
  - Entity data layouts for mods' entities, whose classes the extractor now finds outside `net.minecraft`.
  - Mods' entity data serializers, named after their id in Fabric's `tracked_data_handler` registry.
  - Weathering blocks' next stage, asked of the block itself.
  - Fabric's exact list of synced registries, in its order (`fabric/synced_registries.txt`).
- **Build:**
  - Registries outside the `minecraft` namespace.
  - Mod packs' entries in the built-in data-driven registry lists.
  - F&F's classes mapped in `crates/data/build/modded.rs`.
- **Server, in `crates/server/src/modded/friendsandfoes/` and beside the vanilla code it extends:**
  - The config file, `config/friendsandfoes.json`.
  - Biome modifications: spawns, the buttercup patch, and the full biome data clients then get.
  - Moobloom variants and their sync packet.
  - The crab and penguin eggs and the copper buttons.
  - Spawn rules for F&F's mobs.
  - The iceologer and illusioner custom spawners. Their draws are made; the mobs spawn once they exist.
  - The four structure types and six processors, with F&F's own placement of processed entities.
- **Harness:**
  - Registry data is compared with compound keys sorted: Java orders a modified biome's attributes by identity hash.
  - F&F's egg sounds count as random-pitched.

### Milestone 2: worldgen (done 2026-12-22)

Two parity groups check it against the modpack's Fabric server:

- `friendsandfoes-world`, on a generated world set up as the vanilla `locate` group sets it up: `/locate` finds the
  iceologer cabin, illusioner shack, training grounds and Beekeeper Hut where Fabric does, and plains, taiga and savanna
  villages, whose house pools F&F extends. Every structure start the searches save matches, piece by piece, with biomes
  and the worldgen heightmaps.
- `friendsandfoes-structures`, on the flat world: each structure's pieces placed with `/place jigsaw`, a village's
  beekeeper area and the buttercup patch. Every block, block entity, light level, entity, packet and log line matches.

What it took:

- **Village beekeeper areas** in the house pools (`modded/friendsandfoes/villages.rs`).
- **The citadel's pillars** written to the live level as `LevelChunk.setBlockState` writes them.
- **F&F's entity placement:** block-attached entities keep their template's `block_pos`, as F&F leaves it.
- **Vanilla fixes the structures showed**, for any template entity:
  - The turned yaw is kept past a full turn.
  - A hanging entity turned back to its default facing is still sent as changed.
  - An old `AngerTime` survives the save a structure's mob goes through before it joins the level.
- **Extraction:** Fabric's feature order per generator (`fabric/feature_order.txt`), which matched Calcite's.
- **Harness:**
  - Steps that wait for a reply up to a limit of their own.
  - Wolf variants shown as ids.
  - The structures group runs with the level random pinned.

Left for the mobs' milestones: the four structure pools that hold F&F's own mobs (the moobloom in the Beekeeper Hut,
the wildfire in the citadel, the iceologer, and F&F's illusioner in the shack and training grounds). The parity group
places everything around them.

**Until the mobs exist, don't run this build on the real world.** Calcite drops an entity it can't create when its
chunk loads, and the chunk is saved without it. That covers F&F's mobs already in the world (penguins and the rest; the
moobloom, crab, penguin and rascal are ported) as well as those in newly generated structures.

Not matched on purpose: F&F's citadel check throws on Fabric 26.4 and 26.4.1 wherever it meets solid ground (see
[MODDED-CONTENT.md](MODDED-CONTENT.md)); Calcite does what F&F meant.

### Milestone 3: passive mobs (done 2026-12-23)

**Moobloom (done 2026-12-22).** The `friendsandfoes-mooblooms` group matches the Fabric server:

- **Variants.** A spawned moobloom takes a variant from those whose biome tag holds its biome; one loaded with an
  unknown variant becomes the buttercup. Feeding it another variant's flower changes it.
- **Interactions.** Suspicious stew from a bowl, milk from a bucket, wheat. A spawn egg hatches one.
- **Shears.** F&F's own `transformToCow` makes a plain cow with the moobloom's health, place, turn, name, persistence and
  invulnerability, then drops five flowers.
- **Flowers.** Adults plant their flower, a tall one in two halves, over many ticks.
- **Bees.** F&F gives every bee a goal to pollinate the nearest adult moobloom, so bees draw for it from their random
  whether or not one is near.

The mob is `MobKind::Moobloom`, under `crates/server/src/game/entities/mob/friendsandfoes/`, and reuses the cow's goals
and the mooshroom's sounds. Its variant's place in the entity data is looked up by name, as the data ids are a modpack
build's own. A hurt bee sets a flag that ends the pollination goal, where `BeeEntityMixin` cancels it.

**Crab (done 2026-12-22).** The `friendsandfoes-crabs` group matches the Fabric server:

- **Spawning.** A spawned crab takes a size from the level's random, its place as home, and a wave cooldown of 20 to 40
  seconds from its own random.
- **Waving.** A crab with no cooldown stops, turns to the nearest player it sees and waves for 41 ticks, then draws its
  next cooldown.
- **Eggs.** A crab with an egg goes home, picks a burrow on sand or mud within 16 blocks, walks to it and lays 1 to 4
  eggs over 100 ticks, sending dig particles every 5 game ticks. Then it is in love for 600 ticks.
- **Dancing.** A crab near a jukebox that starts playing dances until the music stops, checked every 20 ticks.
- **Breeding.** Kelp tempts and feeds it. Two crabs in love give the one that breeds an egg and experience, and no young.
- **Growing up.** A baby drops a claw when it grows up. Hatched crabs take their place as home.
- **Moving.** It walks up walls (`ModWallClimber` navigation), makes a step sound every 0.175 of its stride, and its look control
  rests while it climbs.

The mob is `MobKind::Crab` with a brain of its own: `friendsandfoes/crab.rs` and `crab_brain.rs`. F&F's four memories
and three activities join `calcite_ai`'s lists under their `friendsandfoes:` ids, and brains are saved under full ids.

Three things the group found, which the other mobs will meet too:

- `AnimationMath.toLengthInTicks(seconds)` is `ceil(seconds * 20) + 1`: a 2-second wave lasts 41 ticks.
- `isCloseToHomePos(d)` compares the squared distance with `d` itself.
- F&F spawns breeding experience where the crab stood when it bred, before it moved that tick.

The harness gained `align_clock`: the two servers' game times differ, so a task that acts on multiples of the game
time is stepped to a shared phase first, out of the transcript and the console.

**Penguin (done 2026-12-22).** The `friendsandfoes-penguins` group matches the Fabric server:

- **Spawning.** A spawned penguin holds 36 seconds of breath (720) and waits 15 to 60 seconds before it first flaps.
- **Flapping.** It stops, faces the nearest player it sees, and flaps for 37 ticks, now and then dropping a feather. Its
  move control rests meanwhile. F&F plays the flap at a pitch from an unseeded `java.util.Random`, so the harness masks
  that pitch.
- **Eggs.** A penguin with an egg picks any spot within 16 blocks it could stand on, walks there, and lays at once.
- **Breath.** Short of air (below 140) it swims for the nearest open block above; out of water its breath refills at once.
  Under water it swims at 1.25 times its speed with its own drag, and sinks slowly while it has no target.
- **Avoiding.** It keeps away from a pufferfish or drowned it sees, for 5 to 10 seconds.
- **Breeding.** Fish tempts and feeds it; two in love give one an egg.
- **Boats.** In water beside a player in a boat, it keeps them company and gives them `penguins_glide`. The boat's speed-up
  from that effect is the client's doing (`AbstractBoatMixin.controlBoat`): the client drives its own boat.

F&F's mobs other than the moobloom now live behind one arm of `MobKind`, `MobKind::Fnf`, which hands each of Calcite's
dispatch sites to `friendsandfoes/fnf.rs`. All 18 of F&F's memories and 9 activities are in `calcite_ai`'s lists.

`getSpeed()` overrides reach further than travel: vanilla's `PathNavigation` measures stuck and timed-out paths with
`mob.getSpeed()`, so a penguin crawling to its egg spot gives up its path where Fabric's does only with that speed.
`Living.speed_override` carries a mod mob's own speed for both.

**Rascal (done 2026-12-22).** The `friendsandfoes-rascals` group matches the Fabric server:

- **Hide and seek.** A player in survival or adventure within six blocks it sees has found it. Within five, it stops,
  faces them, nods (20 ticks in), and after 91 ticks vanishes in a cloud, invisible for ten seconds, trying 64 spots among
  a mineshaft's pieces to reappear more than ten blocks off, and runs from that player for ten seconds. The third time
  the same rascal is found it throws F&F's good reward (a bundle by default) and leaves for good.
- **Advancement.** Each reward fires `friendsandfoes:complete_hide_and_seek_game`; the advancement is won.
- **Blows.** A player's blow only annoys a rascal without a name: a hurt sound, angry particles, and at the third it
  vanishes. Anything else hurts it as usual.
- **Sounds.** Silent while it hides or waits; all its own sounds take F&F's unseeded pitch, masked by the harness.
- It is an `AgeableMob`, not an animal: it despawns far from players and calls every 80 ticks, not 120.

F&F's three advancement triggers (`tame_glare`, `activate_zombie_horse_trap`, `complete_hide_and_seek_game`) are now
parsed by `calcite-advancements`; before, their advancements loaded but could never be won. The other two fire with the
glare and the zombie horse trap.

The harness hides the moves of a mob still running or turning when a step ends (the rascal, the dancing crab), and
reads its place from its data instead: each server's tracker keeps counting its 3-tick update phase through the frozen
time between steps, so the two send such moves a tick or two apart.

**Glare (done 2026-12-22).** The `friendsandfoes-glares` group matches the Fabric server:

- **Taming.** Glow berries tame a wild glare one time in three, with heart or smoke particles. Taming fires
  `friendsandfoes:tame_glare` before the hearts, and the advancement is won. A tamed glare has 30 health. Its owner sits
  it down and stands it up with an empty hand, and a blow stands it up too.
- **Picking up berries.** A glare picks up glow berries within a block when its pickup has cooled down and its mouth is
  empty. It eats one (healing twice the food's nutrition, with 7 item particles) and drops the rest.
- **Shaking vines.** A glare finds a cave vine with berries within 16 blocks, and 8 up or down, flies to it, and rustles
  it until, after five seconds, the berries may fall. This takes the `minecraft:harvest/cave_vine` loot table.
- **Avoiding.** A wild glare keeps away from the nearest monster it sees, for 5 to 10 seconds.
- **Dark spots.** A tamed adult out of the sun, or out at night, picks a dark spot within 16 blocks (block light 0, room
  for it, and something to stand on), flies there, and sulks for 10 seconds. While it sulks, every monster within 24
  blocks glows for 10 seconds.
- **Breeding.** Two tamed glares in love breed a young that their owner owns. The young is tamed and draws nothing from
  its parents. The parent's own cooldowns are drawn again.
- **Flying.** F&F's flying navigation keeps out of fire, water, lava, cocoa and fences. It does not move while the glare
  sits or sulks. Its own travel uses no gravity, and it never checks a fall, so its fall distance grows but is never
  reset. Its stroll keeps its last path and flies it again for up to 20 strolls.

Five things the group found:

- **Registered memories.** Java's brain finds a memory it never registered neither present nor absent. F&F registers its
  `MEMORY_MODULES` up front, and the glare's activities ask after `glare_is_idle`, which no task or sensor names. Calcite
  only registered what a task or sensor named, so the glare never left its idle activity. All four F&F brains now
  register F&F's whole list (`Brain::build_remembering`).
- **Shared paths.** The stroll caches the very `Path` object the navigation follows, so the path keeps advancing after
  it is cached. The copy here is brought up to date after every navigation tick.
- **Computed loot flag.** F&F's `canPickUpLoot()` is worked out (no cooldown, empty mouth), and the save writes that,
  whatever `CanPickUpLoot` the glare was loaded with.
- **Box size.** A glare keeps its type's unscaled 0.875 by 1.1875 box until its baby flag changes, because 26.4
  recomputes dimensions only on a refresh.
- **Movement speed.** A glare's first tick instantiates its movement speed (`removeFrost`), and vanilla's tracker sends
  attribute-only changes on its own 3-tick beat. The scene sorts a step's attribute updates to its end
  (`attributes_last`).

The harness also learned that `data merge` merges NBT deeply: `Brain:{memories:{}}` clears nothing.

**Tuff golem (done 2026-12-22).** The `friendsandfoes-tuff-golems` group matches the Fabric server, and the
`friendsandfoes-structures` group places a whole stronghold with its library golem:

- **Building.** A carved pumpkin or jack o'lantern on any wool on tuff builds one, before vanilla's golems are tried
  (`CarvedPumpkinBlockMixin`). It faces the pumpkin's way, takes the wool's color, and nearby players are counted as
  summoning it. A dispenser places a pumpkin over wool on tuff, whatever the config says.
- **Spawning.** Summoned by a mob or a command it faces a random quarter. Every new golem stands at home, still for ten
  seconds, and is awake for 6000 to 8000 ticks before it first goes home.
- **Hands.** Tuff heals a hurt golem by 5. Dye changes its color. Honeycomb glues it in place (wax particles) and an
  axe scrapes it free, without wearing the axe. Anything else it takes one of to hold up (slower then, 0.175). With
  something in hand it gives it back, to the ground outside creative. While a pose change plays (11 to 29 ticks) it
  takes the interaction but does nothing.
- **Sleeping.** Once its cooldown runs out it walks home, slides the last two blocks, faces home's way and sleeps for
  5 to 10 minutes, holding what it held. A blow or an item wakes it, and it waits 6000 to 8000 ticks again. It walks to
  home's block by `(int)` casts, so a golem whose home has a negative coordinate aims a block off and never settles.
- **Idling.** It looks at players, tuff golems and iron golems within 6 blocks, strolls, and walks to what it looks
  at. It neither looks nor walks while new, mid-change, glued or asleep.
- **Body.** Lightning (through a damage source that names the bolt, which vanilla's doesn't) and berry bushes cannot
  hurt it. It never runs out of air, drops what it holds when killed, cannot be leashed while it sleeps, and stays
  pushable unless it sleeps in a bed.
- **Tempting.** Every vanilla `TemptGoal` mob follows the nearest tuff golem holding its food when no player tempts
  it, even during the goal's calm-down, and stops 2.5 blocks short (`TemptGoalMixin`).
- **Strongholds.** Each library, until it has one, places a golem three times in four, wherever the chunk is: asleep
  at one of four spots, facing a random quarter, holding a book enchanted at level 30 by the enchanting table's choice,
  chosen twice. Its draws come from the structure's random, so every later piece in the chunk follows them.

Found on the way: our glare's own `entity_interact` event named the player as its source; F&F names the mob.
`place structure` over another structure's container drops the container's items on Fabric and not in Calcite; the
stronghold scene sits in a square of its own until that is ported.

**Barnacle (done 2026-12-23).** The `friendsandfoes-barnacles` group matches the Fabric server:

- **Body.** A `Monster`: hostile sounds, 10 experience plus its gear's, gone far from players and in peaceful, never
  leashed. It swims with the axolotl's smooth control on a water-bound navigation, turns its whole body (head limits of
  1), isn't pushed by currents, and moves with `MovementEmission.EVENTS` (game events, no swim or step sounds). Out of
  water it loses a breath a tick from what it had before the tick and drowns at -20; in water it has 300.
- **Sounds.** Ambient (every 160 ticks), hurt and attack sounds are quiet and pitched by F&F's own unseeded random. The
  ambient sound is a fixed-range event heard 32 blocks away, which Calcite now honours for a registered sound
  (`fix_sound_range`); death is a plain voice.
- **Brain.** Fight, avoid, hide, idle, first valid wins. It hides in kelp or seagrass on the sea floor within 16
  blocks (picked at random, 10 to 60 seconds between searches), keeps away from axolotls, pufferfish and nautiluses
  for 5 to 10 seconds, and hunts fish and squid it sees within 8 blocks, then leaves fish alone for two minutes. A
  living attacker it may attack makes it angry for 20 seconds. `getTarget` is its brain's attack target, as Java checks
  it (`asValidTarget`): it sinks slowly while it has none, and a target that just died no longer counts.
- **Tentacle.** A player in the water (or in a boat that is) in survival or adventure, in sight and held by no other
  barnacle, is approached for up to ten seconds, grabbed within six blocks of its mouth (or the boat is), bitten after
  14 ticks, then dragged a block from the mouth and down for up to 40 seconds: 2 damage every second to a player,
  1.2 every half second to a boat. A boat takes the pull at the end of its own tick (`AbstractBoatMixin`). It lets go
  when the player gets free, dies or is out of the water for a second, or when it is hurt (20 to 40 seconds, else 3 to
  6 after a miss). Its pose shows the tentacle, and its bite for 8 ticks.
- **Spawning.** Already ported with the worldgen: oceans, at night, deep and mostly under cover.

The squeeze and the pull are effects the game applies after the barnacle's tick (`Effect::Tentacle`); the squeeze
carries where the barnacle was when its brain squeezed, since Java hurts at once.

### Milestone 4: hostile mobs (done 2026-12-23)

The mauler, the wildfire, the iceologer with its ice chunk, F&F's illusioner, and their raids and patrols.

**Iceologer and ice chunk (done 2026-12-23).** The `friendsandfoes-iceologers` group matches the Fabric server:

- **Iceologer.** A spellcaster illager like the evoker: 24 health, 10 experience, F&F's own sounds (its ambient sound
  is also its celebration). It floats, flees players (and iron golems, if the config says) within 8 blocks, strolls,
  and looks at players and mobs. It targets whoever hurts it (not raiders), then players, iron golems, villagers and
  glow squids. A config that turns it off discards it on its next tick.
- **Spells.** `SummonIceChunkGoal` (30 ticks to cast, every 160) conjures an ice chunk over the target, owned by the
  iceologer; `SlowTargetGoal` (20 ticks, every 220) sets a living target that can freeze to 400 frozen ticks. They show
  as the evoker's fangs and the illusioner's blindness spell, as F&F has it.
- **Ice chunk.** Invulnerable and weightless, as high over its target as the target's height squared (at most six
  blocks). Its fall time (60 to 100 ticks) and idle time (10 to 20) come from F&F's static random, as defined values,
  so they are not sent as changes. It plays its summon and ambient sounds at 10 and 40 ticks old, follows a moving
  target at 0.2 a tick while it hangs, then falls 0.05 faster each tick. Landing, it hurts every living one in its box
  (0.2 wider), except its owner and the owner's allies, for 12 (magic, or indirect magic from the chunk and owner), and
  sets them to 400 frozen ticks if they can freeze; then it shatters (sound, 16 blue ice particles). It also shatters
  after 600 ticks, or when its target is a player in creative or spectator.
- **Raids.** F&F's `RaiderType` entries `FRIENDSANDFOES_ICEOLOGER` {0,0,0,0,1,1,0,1} and `FRIENDSANDFOES_ILLUSIONER`
  {0,0,0,0,1,0,1,1} follow vanilla's five; with either illager in raids, the evoker's last wave is 1, not 2. They get
  no bonus spawns. One the config keeps out of raids is still made (an entity id) and may be named leader, but never
  joins, as `RaidMixin` wraps `joinRaid`; a recruit of that kind never joins either.
- **Patrols.** `PatrolSpawnerMixin`: after the pillager is made, the first member of a patrol standing in a
  `has_illusioner` biome (illusioner on and spawning) or a `has_iceologer` biome (iceologer on and spawning) is that
  illager instead, once a tick.
- **Spawning.** F&F's lone iceologer spawner was ported with milestone 1; the cabin's iceologer with milestone 2.

**Illusioner (done 2026-12-23).** F&F's own illusioner; the `friendsandfoes-illusioners` group matches the Fabric
server:

- **Body.** A spellcaster illager with a bow (given before the illager's own `finalizeSpawn`), 24 health, 5 experience,
  vanilla's illusioner sounds. It floats, flees iron golems (0.6/1.0) and creakings (1.0/1.2), shoots like vanilla's
  illusioner (`RangedBowAttackGoal` 0.5, 20, 15), strolls and looks about. It targets whoever hurts it (not raiders),
  then mannequins, players, villagers and iron golems. A config that turns it off discards it on its next tick.
- **Blindness.** On hard, a new target is blinded for 200 ticks (vanilla's illusioner: 400), 20 ticks to cast, every
  180.
- **Illusions.** Hurt by anyone but a raider, an illager's friend or a creative player, while it may: a mirror sound,
  invisibility (60 ticks), 16 clouds, then a ring of nine points nine blocks out from where it stood. It hides at one
  point drawn from its random (`tryToTeleport`: from eight below, sixteen heights up, `randomTeleport` with nothing
  ruled out) and leaves an illusion at each other: a bowman with its health, made where it stands and kept only if it
  can stand at its point. It may not do it again for 600 ticks; with no target it calms at a third of that. An
  illusion is hurt by nothing but a living one's blow, which makes it vanish (sound, clouds); it goes when its 600
  ticks are up or its illusioner dies or leaves. Raiders and the illagers' friends can't hurt an illusioner at all.
  Ring size, lifetime and invisibility come from the config.
- **Raids and patrols.** As the iceologer's: F&F's raider type for it, and the patrol swap in `has_illusioner` biomes.
- **Villagers.** `VillagerHostilesSensorMixin`: villagers fear F&F's illusioner and iceologer within 12 blocks.

**Mauler (done 2026-12-23).** The `friendsandfoes-maulers` group matches the Fabric server:

- **Body.** A neutral `Animal` (it never breeds) with goals: floats, leaps (0.4), bites (melee 0.5, 20 health, 8
  attack damage at size 1), strolls avoiding water, looks at players and about. It hunts the `mauler_prey` tag's
  pathfinders (chickens, rabbits, frogs and baby zombies; the tag's slimes are no pathfinders), which its goal reaches
  through `Prey::Mod`, and bites back
  whoever hurts it. Its bite is a plain hurt by `mob_attack`: no knockback, no post-attack effects, no last-hurt-mob.
  Angry, it runs at 0.5 instead of 0.3; its anger (20 to 50 seconds) is the neutral mobs' clock, kept in `ANGER_TIME`
  and `ANGER_END_TIME`. Its coat is the biome's (desert, badlands or savanna).
- **Sounds.** A growl (unless it runs angry or lies burrowed), hurt and bite sounds at F&F's static random's pitches;
  each step also bites the air while it runs angry along the ground.
- **Burrowing.** Calm, by day, standing, after a three-to-five-minute wait and one time in a thousand, it burrows into
  sand, red sand, dirt, coarse dirt or grass for 600 to 1200 goal ticks (counted every other tick): still,
  invulnerable, not pushed, its other goals waiting. A hurt or a fight brings it up. Its very first wait is drawn as
  F&F's `defineSynchedData` runs, before anything seeds its random; Calcite draws it from a random of its own, and the
  parity scene masks it.
- **Experience.** A sneaking player feeds it an enchanted item or book (not while angry): it stores the minimum cost of
  the enchantments, curses aside, up to 1395, eats a stack's one or takes an unstackable whole (not from a creative
  player), and grows by up to 125% in scale, health and bite, its box refreshed on its next tick. Glass bottles take
  seven points each as bottles o' enchanting (`Held::SwappedAndGiven`).

**Wildfire (done 2026-12-23).** The `friendsandfoes-wildfires` group matches the Fabric server:

- **Body.** A fire-immune `Monster` of the citadel (120 health, 10 experience, knockback 32, not knocked back), hurt by
  water, falling slowly, taking no fall damage, walking through fire and lava but not water. Its allies (the
  `wildfire_allies` tag: wildfires, blazes, wither skeletons) count as such when neither has a team.
- **Shields.** Four, shown in its entity data. While any holds, a hurt does no damage; each quarter of its health soaked
  breaks one (a sound), and a living attacker takes 8 back from its `mob_attack`. Any hurt puts the regrowth back to 15
  seconds; then one shield grows back. Generic and killing blows hurt it plainly; fire it stands in and its allies
  don't hurt it.
- **Brain.** Core (look, walk, three cooldowns), idle (it fights the nearest player it sees, else the nearest player
  within 32 blocks; strolls, walks to what it looks at, waits), fight, and avoid (away 16 blocks at 1.4). Fighting:
  it summons one or two blazes about it until it has two out (they keep its uuid as `WildfireUuid` and free a place
  when they die; 30 to 60 seconds' cooldown), fires volleys of eight pieces of shield debris every eleven ticks (up
  to 30, nine seconds; biting every other volley when close, chasing a target it lost sight of; 7.5 to 15 seconds'
  cooldown), and with a player within six blocks rears up and at 20 ticks hits everything within six blocks but its
  allies and creative or spectating players, a ring of smoke for each (7.5 to 15 seconds' cooldown). With all three
  cooling down (or its blazes out) it runs from its target for 5 to 20 seconds, drawn from the level's random.
- **Shield debris.** A small fireball on the wire and on disk that spares the wildfire's allies and rings with F&F's
  impact sound as it lands (`ProjectileState::fnf_debris`; saved and reloaded, it is a plain small fireball, as on
  Fabric).
- **Spawning.** Already ported with the worldgen: the citadel's wildfire.

The shockwave hits only players and mobs: Java's `doHurtTarget` would also hurt an item or other entity in reach.

Every one of F&F's 12 entity types now exists in Calcite, so a world with them loads them all.

### Milestone 5: Mixins (done 2026-12-23)

Already ported with their mobs: bees pollinating mooblooms (`BeeEntityMixin`, the bee goals), the tuff golem's pumpkin
(`CarvedPumpkinBlockMixin`), tempt goals (`TemptGoalMixin`), the barnacle's boats (`AbstractBoatMixin`), raids and
patrols (`RaidMemberMixin`, `RaidMixin`, `AddCustomRaidMemberMixin`, `PatrolSpawnerMixin`), villager hostiles
(`VillagerHostilesSensorMixin`), the wildfire's blazes (`BlazeEntityMixin`), the stronghold library
(`StrongholdGeneratorMixin`) and structure entity processors. `LightningEntityMixin` and the `LightningRod*Mixin`s are
empty in 5.0.8; `CommandsMixin` only adds Java stack traces to failed commands' hover text, which Calcite has none of;
`EntityRenderDispatcherMixin`, `IntegratedServerLoaderMixin` and `ParticleResourcesMixin` are the client's.

To port, in this order:

1. Done 2026-12-23: `ChickenEntityMixin`, `RabbitEntityMixin` (chickens at 1.4 and rabbits at 2.2 flee maulers that
   aren't burrowed, within 10 blocks; the goal goes in after the chicken's panic and the rabbit's fear of wolves, and
   finds maulers by type, as a mod's classes aren't in the extracted lineages) and `SnowballEntityMixin` (a snowball
   hits a wildfire for 3). Checked in the maulers and wildfires groups.
2. Done 2026-12-23: `PlayerEntityMixin`: the wildfire crown's fire resistance, and the totems of freezing and illusion
   (F&F's `totems` tag, held in a hand, at half health or less, hurt by an entity but not by fire or a fall);
   `LivingEntityMixin`'s glide effect friction on the ground, for players and mobs. F&F's status effects and potions
   with them: reach's modifier comes from `reachingStatusEffectModifier`, and beacons take reach as a first-tier power
   (`registerBeaconEffects`). The potions brew from F&F's recipe data with no code. Checked in the totems group: both
   totems, the illusions (a mannequin each, set on by the zombie after the player, gone at a blow), a gliding zombie,
   and reach from an effect and from a beacon. Not checked there: the crown, as the harness's player never runs its own
   tick; `penguins_glide` on a boat, which only the controlling client's `controlBoat` feels; and the totems in other
   mods' equipment slots (`getTotemFromCustomEquipmentSlots`), as Paul's server has no such mod.
3. Done 2026-12-23: `ServerWorldMixin` and the `ZombieHorse*Mixin`s: the zombie horse trap. After every block-ticking
   chunk's `tickChunk`, in a thunderstorm, F&F rolls the level's random once more (one in 100000) for lightning, which
   with mobs on may leave a trapped zombie horse (no lightning rod check, unlike vanilla's skeleton trap). Every zombie
   horse saves `ZombieTrap` and `ZombieTrapTime`; a trap goes after 18000 ticks, persistent or not. The first player
   within ten blocks who is neither in creative nor a spectator springs it: lightning for show, the horse tame with a
   zombie on it, three more zombie horsemen pushed apart, each zombie kept with an iron sword and a chainmail helmet if
   it had none, both enchanted afresh, and F&F's `activate_zombie_horse_trap` for the player. The trigger goal stays
   in the horse's selector, idle, once sprung. Where Java would fail on a null zombie (peaceful), Calcite only
   flashes. Checked in the `friendsandfoes-zombie-horses` group, whose thunderstorm grows wheat by the level's random
   after F&F's rolls (it fails with the roll off).
4. Done 2026-12-23: the beekeeper villager. The profession, its job sites (`#friendsandfoes:beekeeper_acquirable_job_site`),
   honeycomb as its requested item, its work sound and trades, and `PointOfInterestTypesMixin` (beehives hold one
   worker) all come with the extracted data and F&F's data; the house is the Beekeeper Hut (milestone 2). Code:
   `VillagerTaskListProviderMixin` swaps `WorkAtPoi` for `BeekeeperWorkTask`, whose `useWorkstation` empties a full
   hive at the job site (shear sound at the block's corner, neutral; honeycomb from `harvest/beehive` with new shears
   and no entity; no bees let out, no game event) and whose `stop` empties the main hand. Its shears branch in `start`
   never runs, as `useWorkstation` has just emptied the hive. `registerGifts` adds F&F's beekeeper gift for heroes of
   the village. With `enableBeekeeperVillagerProfession` off the profession's job-site predicates refuse every site and
   the task is vanilla's. Checked in the `friendsandfoes-beekeepers` group (harvest, first trades, the gift); the
   config switch is not, as the two servers would need another config.
5. Done 2026-12-23: `RecipeManagerMixin`, recipes the config turns off (each wood's beehive; the copper button and the
   four waxed ones). In 26.4 the mixin filters the recipe map that `RecipeManager`'s constructor builds, but recipes are
   a registry: `/recipe` still names them (resolved through the registry; `give` adds them to the book with no
   displays, fires `recipe_unlocked`, and reports failure; `*` counts them, as `getLearnableRecipes` was gathered
   first), while nothing crafts them, the recipe book shows none, property sets leave them out, and advancement rewards
   and saved recipe books skip them (`byKey`). Calcite keeps them registered but unmapped (`finalize_unmapping`,
   `RecipeData::mapped_id_of`). Checked in the `friendsandfoes-config` group, whose servers read a config with copper
   buttons, the acacia beehive and the beekeeper turned off; it also checks item 4's switch (the beekeeper forgets its
   hive and its profession).
6. Done 2026-12-23, with item 2: the mannequin mixins (`MannequinMixin` and the empty `Mannequin*Mixin` bases). A
   mannequin saves `FriendsAndFoesIsIllusion` and `FriendsAndFoesTicksUntilDespawn` where F&F is; an illusion counts
   down and goes (mirror sound, a puff of cloud) when its time is up or its player is gone or dead, and at any blow.
   Its player is not saved, so a reloaded illusion only runs out. Checked in the totems group.
7. Done 2026-12-23: `SpawnHelperMixin`, `StructureTemplateEntitySpawnMixin` and `PatrolSpawnerMixin`'s spawn event
   (`IllusionerOnEntitySpawn`): where `enableIllusioner` and `replaceVanillaIllusioner` are on, a vanilla illusioner
   spawning naturally, at chunk generation or from a structure template is swapped for F&F's: made where it is (its
   own random draws a facing that `copyPosition` replaces), with its age, AI, invulnerability, name, persistence, loot
   pickup and gear (taken, with drop chances), then finalized for the same reason. Naturally the vanilla one is not
   added; at chunk generation its attempt fails and the walk goes on; from a structure template it is still added,
   unfinalized and without its gear (the mixin only skips its `finalizeSpawn`), after F&F's. A patrol is always
   pillagers before F&F's own swap, so it never meets one. Vanilla's data and F&F's never spawn vanilla illusioners
   these ways; only datapacks do. Checked in the `friendsandfoes-illusioner-swap` group, whose datapack gives plains
   only vanilla illusioners as monsters (and whose config turns off F&F's plains spawns); chunk generation can't be
   checked there, as flat worlds have none, nor structures without a structure file of our own.

Found on the way: F&F's iceologer had no `tick_start` call, so a config turning it off left it in the world; fixed.

F&F's static random now has a Calcite twin (`friendsandfoes/random.rs`), which a seeded scene reseeds with 0 as the game
freezes, as the harness's agent does to F&F's. The glare, rascal, barnacle and penguin draw their pitches from it.
Raids and patrols with F&F's illagers have no parity scene: a raid's fifth wave is too slow to reach, and a patrol too
rare.


### Milestone 6: together (done 2026-12-23)

`.modpacks/serverside` holds every server-side mod of the server: Fabric API 0.169.4, Copper Rails 1.1.0, Clumps
26.4.1.1, Chunky 1.5.123, Xaero's Minimap 26.6.4 and World Map 1.47.5, Shulker Box Tooltip 5.4.4, and Friends & Foes
5.0.9 with Beekeeper Hut 3.0.5 and Flowery Mooblooms 3.0.4. All 28 Fabric groups run against it together.

Found on the way: with Clumps, F&F's mob kills showed that Calcite merged an award's orbs before pairing them. Java
pairs each orb as it adds it, so a player sees the first orb's value, then the change when the next one joins it;
Calcite now syncs such a value after tracking (`OrbAwards::unsynced`). Vanilla's joins only count, so they never
showed it.
### Gaps found afterwards (fixed 2026-12-24)

Asked whether every port was complete, a check of what each group really compares found holes in
`friendsandfoes-structures`:

- **Placements that never ran.** `/place jigsaw` takes a depth of 1 or more; the scene's twelve lines with 0 failed on
  both servers alike, so the goats, the training grounds and their target dummy, the citadel's base plate and wither
  skeleton, and the Beekeeper Hut's base plate, tree and bee had never been compared. They now use 1 (the piece and
  what joins it directly).
- **F&F's own mobs in structures.** The pools that hold them (the hut's moobloom, the citadel's wildfire, the cabin's
  iceologer, the shack's illusioner) were left out until the mobs existed, and never added. The scene now places each
  pool where the player sees it, a moobloom fence with its moobloom, and each structure whole, to its full depth, in a
  square of its own, then reads its mobs back.

What that showed, now ported:

- **`V1460Mixin` and `DataFixersMixin`.** F&F registers its thirteen entities in vanilla's DataFixer schema 1460, so
  the fixes for every entity reach them: its structure files, saved by 1.19.2, upgrade their old `Attributes`, and the
  saved spawn bonus (keyed by name) keeps `finalizeSpawn` from drawing a new one. Without it a moobloom drew one, and
  every draw after it shifted. At 4544 F&F adds, ahead of vanilla's fixes, `CopperGolemFix` (its copper golem becomes
  vanilla's, oxidation level to weather state, waxed never weathering) and renames of its lightning rods to vanilla's.
  Both matter for worlds that had F&F before 1.21.9. In Calcite: `calcite_datafix::mods`, switched on at startup when
  the build has F&F (`server.rs`), before anything is upgraded.
- **Body and head of a placed mob.** `placeEntities` sets the body's yaw, then the head's; Calcite set only the yaw,
  which left a goat's head (kept within reach of its body) where loading had put it (`keep_placed_yaw`).
- **What a placed mob still has to send.** Java adds the entity it loaded and finalized; Calcite saves it and loads it
  again, which forgot a slot set back to its first value (a screaming goat's template made calm). The slots the
  finalized entity had yet to send now ride along (`SpawnedEntity::unsent`) and are marked again on the copy.
- The hut's bee, saved with an old anger time, is settled like the beekeeper area's (`OLD_ANGER`), and mobs already
  settled are tagged so their scores, which hold each server's clock, stay out.

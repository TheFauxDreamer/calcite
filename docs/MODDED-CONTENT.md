# Modded content on Calcite

How Calcite runs mods that add blocks and items, and the facts that rest on, taken from decompiled jars on 2026-12-20. The jars are Copper Rails 1.1.0 and
Fabric API 0.169.4+26.4.1 (`fabric-registry-sync-v0` 8.1.14, `fabric-networking-api-v1` 6.4.10,
`fabric-resource-loader-v1` 3.1.8, `fabric-mod-protocol-api-v1` 1.0.6, `fabric-data-attachment-api-v1` 2.2.53,
`fabric-recipe-api-v1` 10.0.25). All of them target
Minecraft 26.4. Calcite reproduces 26.4.1 since `mod-api` merged upstream on 2026-12-23, and every modpack in `.modpacks`
was extracted again on 26.4.1 then. All of Paul's jars load on 26.4.1 except Clumps' 26.4 build, which requires exactly
`26.4`. The Clumps and serverside modpacks therefore run Clumps 26.4.1.1 from `.modpacks/jars`, whose classes are
byte-for-byte those of Paul's 26.4 jar; only its `fabric.mod.json` range differs. Fabric API requires `~26.4`, and
Friends & Foes, its add-ons and Shulker Box Tooltip `>=` a 26.x release. 26.4.1 changes 11 of vanilla's classes
(version constants, the mod list and game rule packets, `Identifier`, `ClientDebugInfo`, the heightmap datafix and
`LevelChunk`'s heightmaps), none of them in mob, AI, block or worldgen code, so the findings below, taken on 26.4, still
hold.

## Building for a modpack

A Fabric server with content mods has blocks and items vanilla lacks, and numbers them its own way. A modpack build of
Calcite takes both from that server, so it loads the mods' blocks from the world instead of turning them into air.

1. **Extract** the modpack's data once, and again whenever its mods change:

   ```sh
   tools/modpack-extract.sh .modpacks/<name> <path>/fabric-api-*.jar <path>/<content mod>.jar ...
   ```

   It lets the build list the extractors it runs, starts a throwaway Fabric server with the jars in
   `.modpacks/<name>/server`, and runs vanilla's reports and Calcite's extractors there against the modded game. The
   command tree is the one exception: it is extracted from the plain game, because commands a mod adds come back
   through its port. `.modpacks/` is not tracked by git.
2. **Build** with the modpack. A separate target folder keeps the vanilla build from being rebuilt each time:

   ```sh
   CALCITE_MODPACK=$PWD/.modpacks/<name> CARGO_TARGET_DIR=$PWD/target/modpack cargo build --release -p calcite-server --features mods
   ```

   The build stops with a message naming `tools/modpack-extract.sh` when the extracted data is missing, or older than
   an extractor's source after an upstream change.
3. **Data is built in.** On Fabric a mod's recipes, loot tables and tags come from its jar, as a hidden data pack per
   mod. The extraction exports those packs, and a modpack build carries them, so a world needs no setup: see "Fabric
   API's mod packs" below.
4. **Players** need the same mods on their client as on the Fabric server. The server sends Fabric's registry sync, so
   their numbering follows the server's; a client without Fabric API is turned away with Fabric's own message.

What the extraction gives a modded block: its states, shapes, sounds, light, placing rules and the vanilla behaviour
of the nearest vanilla class it extends. What it cannot give is code the mod changed with Mixins, or behaviour of its
own. That is ported in Rust through the mod API, as `mods/copper_rails` does.

## Copper Rails 1.1.0

The mod has 12 classes.

**Blocks.** Each of the four blocks is a plain subclass of a vanilla rail class with no overrides. Each copies the
vanilla block's properties with `Properties.ofFullCopy` and swaps in copper sounds (`BlockSoundSets.COPPER`). Each has a
`BlockItem` of the same id.

| Block | Extends | Copied from |
|---|---|---|
| `copper_rails:copper_rail` | `RailBlock` | `minecraft:rail` |
| `copper_rails:copper_powered_rail` | `PoweredRailBlock` | `minecraft:powered_rail` |
| `copper_rails:copper_detector_rail` | `DetectorRailBlock` | `minecraft:detector_rail` |
| `copper_rails:copper_activator_rail` | `PoweredRailBlock` | `minecraft:activator_rail` (vanilla's activator rail is a `PoweredRailBlock` too) |

**Mixins.** They touch only minecart code: `AbstractMinecart`, `OldMinecartBehavior` and `NewMinecartBehavior`.

- **`PoweredRailCheckMixin`:** in those three classes, `state.is(Blocks.POWERED_RAIL)` is also true for
  `copper_powered_rail`, and `state.is(Blocks.ACTIVATOR_RAIL)` is also true for `copper_activator_rail`. Block code is
  unchanged. For example, `PoweredRailBlock` still passes power only between rails of the same block, so copper powered
  rails do not power vanilla ones.
- **`MinecartMaxSpeedMixin` and `MinecartBehaviorMaxSpeedMixin`:** wrap `getMaxSpeed` and replace the result with
  `CopperSpeed.exit(cart, base)`. Only the outermost call is changed, because the calls nest.
- **`PoweredRailPushMixin`:** in `OldMinecartBehavior.moveAlongTrack` only, the powered-rail push constant `0.06` is
  multiplied by `max(1, powered multiplier)` on a copper powered rail.

**`CopperSpeed.boosted(cart, base)`** works out the new max speed:

1. **Find the rail:** at the cart's block position, or the block below if that is not a `BaseRailBlock`. If there is no
   rail, the result is `base`.
2. **Multiplier:**
   - powered copper rail: the powered multiplier
   - unpowered copper powered rail: 1.0
   - other copper rails: the rail multiplier
   - non-copper rails: 1.0
   - a multiplier below 1 returns `base × mult` at once
3. **Curve** (`NORTH_EAST`, `NORTH_WEST`, `SOUTH_EAST`, `SOUTH_WEST`):
   - with `corner_momentum` on, and the cart marked fast in the last 20 game ticks: the result is the cart's horizontal
     speed, clamped between `base` and `min(CORNER_CAP, base × max multiplier)`
   - otherwise: `base`
4. **Straight track** (`EAST_WEST` or `NORTH_SOUTH` only; slopes return `base`):
   - The boosted speed is `base × mult`.
   - It looks ahead `ceil(boosted) + 1` blocks in the direction of travel (the sign of the motion along the axis; 0
     counts as positive).
   - A curve ahead, with corner momentum on, caps the speed at `max(base, CORNER_CAP)` and stops the scan.
   - A non-copper block, or a different shape ahead, returns `base`.
5. **Marking fast:** whenever the result exceeds `base`, the cart is marked fast at the current game time. These marks
   are kept in a `WeakHashMap` and are not saved.

`CORNER_CAP` is the Java system property `copperrails.cornerCap`, default 0.5.

**Config.** `config/copper_rails.properties`. It is reread on access when its modification time changes, at most every
2 seconds. If the file is missing, it is written with a fixed comment header.

| Key | Default | Range |
|---|---|---|
| `copper_rail_speed` | 2.0 | 0.25 to 3.5 |
| `copper_powered_rail_speed` | 2.0 | 0.25 to 3.5 |
| `corner_momentum` | true | |

**Command.** `/copperrails`, at the gamemaster permission level (op 2). Every branch ends by sending the status to the
source and to ops (`sendSuccess(..., true)`).

- `/copperrails` shows the status.
- `/copperrails speed rail|powered|both <multiplier>` takes a `DoubleArgument` from 0.25 to 3.5.
- `/copperrails cornermomentum <enabled>` takes a boolean.
- `/copperrails reload` rereads the file.
- The status line is:
  `[Copper Rails] Copper Rail: %.2fx (%.1f blocks/s)  |  Copper Powered Rail: %.2fx (%.1f blocks/s)  |  Corner momentum: ON/OFF`.
  The blocks per second are the multiplier × 8.

The creative-tab additions are client-side and need nothing from the server.

## Fabric registry sync (`fabric-registry-sync-v0` 8.1.14)

### Which registries are synced

`FabricRegistryInit` marks these built-in registries SYNCED:

- block, item, entity type, block entity type, fluid, mob effect, potion, sound event, particle type
- custom stat, stat type, command argument type, command suggestion type, context key set, menu, attribute
- villager type, villager profession, game event, number format type, position source type
- data component type, data component predicate type, map decoration type, consume effect type
- recipe display, slot display, recipe book category, point of interest type, debug subscription

A registry becomes MODDED when an entry outside the vanilla namespaces is added, or any entry is added after bootstrap
(`MappedRegistryMixin.onChange`).

`RegistrySyncManager.createAndPopulateRegistryMap` sends every registry that is both SYNCED and MODDED. It sends all of
the registry's entries, vanilla ones included, as `id → raw id`. If no registry qualifies, nothing is sent. The
registries come in the order of `BuiltInRegistries.REGISTRY.keySet()`, a `HashMap` of every built-in registry's id
filled in registration order: with Copper Rails and Xaero's maps together that is `block`, `item`, `mob_effect`. A mod's
own registry built with `FabricRegistryBuilder` and the SYNCED attribute goes too, such as Fabric API's
`fabric-object-builder-api-v1:tracked_data_handler` for mods' entity data serializers. The extraction writes the list
Fabric would send to `fabric/synced_registries.txt`, and the modpack build sends exactly those.

### When the server sends it

1. **Before configuration starts** (`ServerConfigurationNetworkAddon.startConfiguration`): the server sends
   `minecraft:register`, listing the configuration channels it can receive, then a vanilla `ClientboundPing` with the
   id `16430876`.
   - A Fabric client answers with its own `minecraft:register`. That makes the server start configuration at once.
   - A vanilla client only answers the ping. The pong with that id makes the server start configuration anyway.
2. **`BEFORE_CONFIGURE`:** `RegistrySyncManager.configureClient` builds the map.
   - If the client can't receive `fabric:registry/sync` (it didn't register the channel), the server disconnects it
     unless every synced registry is OPTIONAL. The message says the server requires "Fabric API", or "Fabric Loader and
     Fabric API" when the client brand isn't `fabric`. It then lists up to four mod namespaces, and ends with
     "Contact the server's administrator for more information!".
   - Otherwise it adds `SyncConfigurationTask` ahead of vanilla's tasks.
3. **The task:** sends one `fabric:registry/sync` packet and waits for the client's `fabric:registry/sync/complete`.
   Then vanilla's tasks run: known packs, registry data, tags, and so on. Tags carry raw ids, so they must follow the
   remap.
4. **The rest of Fabric's configuration** runs only for a client that registered each channel, as a real Fabric client
   does: see "The whole configuration handshake" below.

### `fabric:registry/sync` payload layout

Sent in configuration as a clientbound custom payload. Fabric splits payloads over 1 MiB (`FabricPacketSplitter`); this
one is far smaller. Strings are vanilla `writeUtf` strings: a VarInt length, then UTF-8 bytes. The namespace
`minecraft` is written as an empty string.

```text
VarInt  registry namespace groups
  repeat:
    Utf     registry namespace ("" = minecraft)
    VarInt  registries in this namespace
      repeat:
        Utf     registry path
        Byte    attributes (bit 0 = OPTIONAL)
        VarInt  id namespace groups
          repeat (namespaces in order of first appearance, ids sorted by raw id within a namespace):
            Utf     id namespace ("" = minecraft)
            VarInt  bulks (runs of consecutive raw ids)
              repeat:
                VarInt  first raw id - last raw id written before it (lastBulkLastRawId; starts at 0 per registry)
                VarInt  bulk size
                Utf × size  id paths
```

`lastBulkLastRawId` runs across namespaces within a registry. It starts at 0 for each registry, and a bulk's first raw
id is `lastBulkLastRawId + diff`. The ids are 0-based, so the first bulk of a registry that starts at raw id 0 has a
diff of 0.

`fabric:registry/sync/complete` (serverbound, configuration) has an empty body.

### What the client does with it

`ClientRegistrySyncHandler.apply`:

- **Missing entries:** if the server lists an entry the client doesn't have, the client disconnects with an "unknown
  remote entries" message that lists the namespaces.
- **Remap:** otherwise each registry is remapped in REMOTE mode to the server's raw ids, and the client sends `complete`.
- **Block states:** after a block remap, `StateIdTracker` rebuilds the global block-state list. It sorts the blocks by raw
  id and appends each block's possible states in order. Calcite's state ids must therefore come from the same block
  order. A `blocks.json` dumped on the Fabric server, which lists blocks in registry order, gives that.

## The whole configuration handshake

What a Fabric server sends a Fabric client with Fabric API, checked packet by packet against the pilot's Fabric server
(see "Checking against Fabric"). Each task goes only to a client that registered its channel (`canSend`).

1. `minecraft:register` with the server's configuration channels, in its own order, then the ping. For the pilot:
   `c:version`, `fabric:recipe_sync/supported_serializers`, `fabric:accepted_attachments_v1`, `c:register`,
   `fabric:custom_ingredient_sync`, `fabric:mod_protocol/response/v1`, `fabric:registry/sync/complete`.
2. The client's `minecraft:register`. A real client lists `fabric:registry/sync`, `c:version`, `c:register`,
   `fabric:custom_ingredient_sync`, `fabric:mod_protocol/request/v1`, `fabric:accepted_attachments_v1` and
   `fabric:extended_block_particle_option_sync`.
3. Early tasks (`BEFORE_CONFIGURE`; the mod protocol phase runs before registry sync):
   - `fabric:mod_protocol/request/v1`, answered on `fabric:mod_protocol/response/v1`. The body lists the mods' declared
     protocols and a disconnect flag; the pilot's is `00 01` (none, true).
   - `fabric:registry/sync`, answered on `fabric:registry/sync/complete`.
4. Vanilla's `startConfiguration`: brand, server links, enabled features. The tasks Fabric added on `CONFIGURE` are now
   queued ahead of vanilla's, and run in this order:
   - `fabric:accepted_attachments_v1`, empty, answered with the client's accepted attachments;
   - `c:version`, the versions `[1]` as a VarInt array, answered with the client's;
   - `c:register`: version 1, `play`, and the server's play channels (none for the pilot), answered with the client's;
   - `fabric:custom_ingredient_sync`: protocol 1, answered with the custom ingredients the client knows.
5. Vanilla's tasks: known packs, then registry data, tags and the rest.

A Fabric server whose mods add nothing to a synced registry still shakes hands: it sends `minecraft:register`, the ping
and the tasks, and only skips the registry sync, so it lets clients without Fabric API in. A modpack build does the
same; a vanilla build shakes no hands.

The extraction writes what this needs from the live server: `fabric/configuration_channels.txt`,
`fabric/play_channels.txt` and `fabric/mod_protocol_request.bin`. `crates/server/src/connection/fabric.rs` runs the
steps.

## Fabric API's mod packs (`fabric-resource-loader-v1` 3.1.8)

On Fabric, each mod with a `data/` folder becomes a built-in data pack (`ModNioPackResources`, `ModResourcePackCreator`):

- **Id and text:** the mod id. Its title is `pack.name.fabricMod` with the mod's name, its description the mod id, and
  `/datapack list` shows it as `[copper_rails (Fabric mod)]`, without vanilla's gray.
- **Known pack:** `vanilla:<mod id>:<mod version>`, which the server lists to clients with `minecraft:core`.
- **Selection:** required, at the top, and hidden. Hidden packs follow vanilla: whenever the selection is rebuilt they
  are taken out and put back right after `vanilla`, in id order, and only while `vanilla` is selected. `level.dat`
  then lists `vanilla, copper_rails, fabric-convention-tags-v2`.
- **`/datapack`:** hidden packs are left out of the suggestions, and enabling or disabling one fails with `Cannot enable
  or disable Fabric internal pack "<id>".`
- **New worlds:** the default for `initial-enabled-packs` lists the mod packs after `vanilla`.
- **Fabric API's own packs:** `fabric-convention-tags-v2` is one, with 554 files of `c:` tags. Clients get those tags.

The extraction exports each mod pack from the live server to `packs/<id>/data/`, with `packs/index.tsv`, and stops on a
pack that differs from the shape above. A modpack build carries the files (`calcite_data::mod_packs`).

Fabric also adds every mod's `assets/<namespace>/lang/en_us.json` to the server's language (`LanguageMixin`), so the
console names modded items. The extraction writes those to `language/en_us.json`.

At startup a Fabric server writes `data/fabric/registry_entries.dat` into the world: the modded entries of the
registries it checks saves against. It depends only on the mods, so the extraction keeps the Fabric server's copy and a
modpack build writes the same bytes. The world's `level.dat` records the brand `fabric`, which marks it modded.

## What this means for Calcite

- **Block behaviour comes from extraction.** Calcite's extractors already walk a block's superclass chain to the nearest
  vanilla class they know (`crates/data/build/BlockBehaviors.java`, `BlockInteractions.java`, `BlockInsides.java`; rules
  in `crates/data/build/redstone.rs`). Extracted on Fabric:
  - `CopperRailBlock` becomes `RailBlock`, so its redstone rule is `Rail`
  - the copper powered and activator rails become `PoweredRailBlock`, rule `PoweredRail`
  - the detector rail becomes `DetectorRailBlock`, rule `DetectorRail`

  Rail placing, shapes and power then follow. `is_rail_block` (`crates/server/src/world/rails/shape.rs:69`) and
  `same_rail_with_power` (`crates/server/src/world/rails/mod.rs`) need no change.
- **"Behaves like" is needed in three places only**, the minecart checks that compare block names:
  - `crates/server/src/game/entities/minecart/track.rs:89`, `POWERED_RAIL` (used by both minecart behaviours through
    `powered_rail`)
  - `crates/server/src/game/entities/minecart/tick.rs:104`, `ACTIVATOR_RAIL` (old behaviour)
  - `crates/server/src/game/entities/minecart/new_track.rs:114`, `ACTIVATOR_RAIL` (new behaviour)
- **Speed hooks:**
  - `max_speed` in `crates/server/src/game/entities/minecart/tick.rs` (old behaviour) and in
    `crates/server/src/game/entities/minecart/new_track.rs` (new behaviour)
  - the hooks wrap the base `getMaxSpeed`, as the Mixin does, and a furnace cart scales the result afterwards: on
    Fabric `MinecartFurnace.getMaxSpeed` is `super.getMaxSpeed(level) * 0.5` around the mixed-in method
  - the old behaviour's push uses `POWER_BOOST` (`track.rs`)
- **Registry sync goes in configuration:**
  - `crates/server/src/game/configuration.rs` holds vanilla's task queue (`Task`, `ConfigurationListener`).
    `SynchronizeRegistries` is the first task, and its known-packs packet is in `RegistrySync::start`
    (`crates/server/src/registry_sync.rs`).
  - A Fabric sync task must run before it.
  - Before that, the server sends `minecraft:register` and the 16430876 ping, and waits for the client's register or
    pong.
  - `crates/server/src/connection/configuration.rs` drops pongs today, and `custom_payload::read_configuration` drops
    every kept channel.

## Pilot results (2026-12-20)

Copper Rails, built with the pilot modpack (Fabric API + Copper Rails, `.modpacks/pilot`):

- **Extraction:** all 28 extractors ran inside the Fabric server. The reports put the four rails at block raw ids
  1311-1314 and item raw ids 1686-1689, after vanilla's.
- **World round trip:** rails placed by the Fabric server load in Calcite; Calcite saves them; the Fabric server loads
  them back.
- **Registry sync:** Fabric API's own `RegistrySyncPayload.CODEC` decodes the payload Calcite sends to the Fabric
  server's raw ids for all 3005 block and item entries. A client without Fabric API gets Fabric's refusal.
- **Speeds:** the same frozen-tick race on both servers, a cart on vanilla powered rails beside one on copper powered
  rails, checked at 40, 60, 80 and 100 ticks: Calcite's positions equal the Fabric server's to the last digit, including
  the copper cart running off the end of the track.
- **Data:** a datapack made from the jar loaded, with its loot tables and `#rails` tags. The mod packs are now built in
  instead (below).
- **Tests:** the unit tests in `crates/server/src/connection/fabric.rs` cover the sync and the refusal, and the
  `copper-rails` parity group the blocks, `/copperrails` and the carts.

What the pilot taught, for the next content mod:

- Copper Rails needed no Rust for its blocks: their behaviour came from the vanilla classes they extend. Only Mixins and
  the mod's own code needed porting.
- Vanilla code that names a block is where modded blocks fall through. Copper Rails needed `block_behaves_like` in
  three minecart checks; a mod with more Mixins needs more of these.
- A mod's data is part of its behaviour: without the `#rails` tag from its jar, carts would not ride copper rails at all.
- Commands the Fabric server registers end up in its extracted command tree, so that one extractor runs on the plain
  game.

## Checking a mod on its own

A modpack of Fabric API and one mod (`tools/modpack-extract.sh .modpacks/<mod> fabric-api-*.jar <mod>.jar`) checks a
port alone: the harness runs a Fabric group when the modpack's `mods.txt` lists the group's jar, and our server loads the
ports of exactly the mods the Fabric server has. The `.modpacks/serverside` modpack holds all of the server's
server-side mods, for checking them together. Checked together, the mods show orders that one mod alone cannot:
Fabric Loader sorts the mods it resolves by id before running their entrypoints, so commands land in the tree in id
order, and `crates/mods` lists the ports by id to match.

A group that needs seeded entity randomness on the reference (`wild_mobs::SEEDED_SCENES`) works against Fabric too: the
harness hands the seeding agent's jar to Fabric's loader with `fabric.systemLibraries`, so the game's classes see it.

A mod that sends on a wall clock, such as Xaero's player tracker every quarter second, makes no two runs alike. A
transcript's `folded_payloads` names such channels: a payload the same as the last on its channel is left out, and the
step's payloads on those channels go after its other packets. Moving players by teleport then gives every resend the
same bytes on both servers (`xaero-tracking`).

Scenarios in one group reconnect the same player between them, and a mod's state carries over. Chunky keeps a pending
`/chunky confirm` by player name but answers the `ServerPlayer` that asked: after a rejoin, the action runs and its
answers go to the closed connection. The port remembers the player's session for the same result (`chunky`). Files a
mod writes in a format with free choices, such as Chunky's `debug map` PNGs, are compared by what they decode to.

## Checking against Fabric

The network parity harness can use the modpack's own Fabric server as its reference, in place of vanilla. A group listed
in `crates/server/tests/network_parity/fabric.rs` starts `.modpacks/<name>/server` with its mods, and our server with
only the mods the Fabric server has (`CALCITE_MODS`). The client then speaks Fabric's handshake as a real Fabric client
and compares the configuration packets as well as everything in play, the console, `level.dat` and the world's files:

```sh
PARITY_ONLY=copper-rails CALCITE_MODPACK=$PWD/.modpacks/pilot CARGO_TARGET_DIR=$PWD/target/modpack \
  cargo test --release -p calcite-server --features mods --test network_parity network_matches_vanilla
```

`PARITY_CONFIGURATION_LOG=<folder>` writes each side's configuration packets in full, and `PARITY_DUMP=<folder>` the
whole transcripts of a failing session. On a build without copper rails, the group is left out.

The `copper-rails` group (`crates/server/tests/network_parity/copper_rails.rs`) runs, tick by tick with the game
frozen: plain and powered copper track, starts from rest, the end of copper track, a vanilla curve and a copper curve
with corner momentum and without, braking on unpowered copper powered rail, a slope, a copper activator rail ejecting a
rider, priming TNT and stopping a hopper cart, a copper detector rail under a chest cart and a comparator, speeds of 3.5
and 0.5 from `/copperrails`, a furnace cart and a loaded chest cart, and a player riding down powered copper track.

## Seamless pass (2026-12-20)

What the copper rails needed beyond the pilot so that nothing tells a player, or the world, that the server is not the
Fabric one. The `copper-rails` group passes against Fabric with every packet equal.

- **Data built in:** the mod packs, as Fabric loads them, including Fabric API's `c:` convention tags, which clients
  get in their tags packet. Recipes, loot tables, the recipe advancement and the `#rails` tag work without setup, and
  `tools/mod-datapack.sh` is gone.
- **The whole configuration handshake**, so a real Fabric client sees the same packets in the same order.
- **World files:** `level.dat` lists the mod packs and records the brand `fabric` and `WasModded`, and
  `data/fabric/registry_entries.dat` is written as Fabric writes it.
- **Console:** the mods' English text, Fabric's pack wording, and Copper Rails' own lines at the moments the original
  logs them, without a prefix (`Registrar::log` while loading, `Ctx::log` after).
- **Mod text** is encoded as vanilla's codec encodes components: plain text as a bare string, compounds in Java's key
  order.
- **A furnace cart** gets the copper speed before its own halving, as on Fabric.
- **A bug in Calcite's furnace cart**, there before this work: its push was projected with one division where vanilla
  scales twice, which rounds differently once carts go faster than vanilla's top speed.

Differences that remain, none of which a player can see:

- The brand shown on the debug screen is `Calcite`, by Calcite's design (`client-brand` in `crates/server/data/server.toml`).
- The tags packet lists registries and tags sorted by name. Vanilla's order follows Java identity hashes and changes
  from run to run; the contents are equal.
- When a client knows only some of the server's packs, Fabric still trusts the ones it knows; Calcite then sends all
  registry data in full, as vanilla does. A client with the same mods knows them all.
- Copper Rails marks a cart as fast by its UUID, where the original keys a `WeakHashMap` by the cart object, so a mark
  outlives a chunk reload within its 20 ticks. The original rereads its settings within 2 seconds of wall time; the port
  checks every 40 ticks.

## A mod with code inside the game (Friends & Foes)

Friends & Foes needs more than data and hooks: its blocks, mobs, structures and biome changes are Java code that reaches
into the game's own systems. That code lives in the server crate, under `crates/server/src/modded/` and beside the
vanilla code it extends, and the build maps the mod's classes in `crates/data/build/modded.rs`. The plan and what each
milestone took are in [FRIENDS-AND-FOES-PLAN.md](FRIENDS-AND-FOES-PLAN.md). What the extraction learned along the way
serves any such mod:

- Mods' entities have entity data layouts too: the extractor finds their classes outside `net.minecraft`, and names a
  mod's entity data serializer after its id in Fabric's `tracked_data_handler` registry.
- A block's weathering stage comes from the block (`ChangeOverTimeBlock.getNext`), so a mod's copper ages as it does.
- Mod packs' entries join the build's data-driven registries at their place in vanilla's order (path first, then
  namespace), as ids decoded before the data packs load depend on them.
- A biome a mod modifies goes to clients in full. Its attributes are ordered by identity hash in Java, so the harness
  compares registry data with compound keys sorted.

What generating F&F's structures taught (milestone 2):

- **Fabric's feature order is vanilla's.** A biome modification rebuilds `featuresPerStep` with vanilla's
  `FeatureSorter`, from the biomes as modified. The extractor now writes the order each generator ends up with to
  `fabric/feature_order.txt`, including the normal preset's overworld (the extraction server's own world is flat), so a
  drift in generation can be pinned to the order or ruled out. For `.modpacks/fnf` Calcite's order matches line for line.
- **Decoration at the edge of the generated area depends on order.** Neighbours' features overlap, so the chunks along
  the edge of what has generated differ between any two servers that decorate them in a different order. The parity
  harness compares structure starts and the generation view there, and leaves block comparison to `/place`.
- **Structures from older versions.** F&F's templates are from data version 3578. Two things follow:
  - Their wolves and bees keep `AngerTime: 0`, which Java turns into an anger end time from the level's clock as the
    entity loads. A structure's mob is loaded, finalized and saved here before it joins the level, so that save now
    keeps an unsettled `AngerTime` instead of writing `-1`.
  - Their block-attached entities keep the `block_pos` of the world they were built in. Vanilla's placement rewrites
    it; F&F's own placement (`StructureEntityProcessorMixin`) does not, so loading logs "Block-attached entity at invalid
    position" for each one, as on Fabric.
- **Placed yaw.** Java loads a template's entity, which wraps its yaw, then moves it into place with the turned yaw as
  it is, which can lie past a full turn (433.6, or -405 by F&F's sum). The yaw rides in the tag here, so it is put back
  after loading, for every template entity. A hanging entity whose facing ends at its default after passing through
  others is still sent as changed, as Java sends it.
- **Processors that write to the chunk.** `CitadelBottomProcessor` extends pillars with `ChunkAccess.setBlockState`.
  On the live level that now sets the block with its removal and placement effects, without telling clients or
  updating neighbours, as `LevelChunk.setBlockState` does.
- **The citadel on 26.4.** `NoiseColumn` marks solid blocks with `null` in 26.4, and F&F's
  `CitadelStructure.extraSpawningChecks` calls `isAir()` on what it gets. On Fabric, any citadel candidate with solid
  ground in its checked columns throws: `/locate` for it fails with that error. Chunk generation runs the same check
  (before the biome test), so it would throw there too; that wasn't tried. Calcite keeps what F&F meant (solid ground
  rejects the spot). The parity groups leave the citadel's location out and check its pieces with `/place`.
- **Village beekeeper areas.** F&F appends a rigid legacy element of its weight (2 by default) to the plains, savanna
  and taiga house pools at server start; `modded/friendsandfoes/villages.rs` does the same to the loaded pools.

What porting F&F's mobs taught (milestone 3):

- **Brains of a mod's own.** A mod's memory types and activities join `calcite_ai`'s `MemoryKind` and `Activity` under
  their full ids (`friendsandfoes:crab_burrow_pos`), and a brain saves memories under full ids, as Java writes them.
- **Mods' timing helpers.** F&F times its tasks from animation lengths, `ceil(seconds * 20) + 1` ticks: one more than
  the seconds suggest.
- **Game time.** The Fabric and Calcite servers in a parity run start at different game times. A task that acts on
  `time % n` sends its packets on different ticks unless the clock is aligned first (`align_clock` in the harness).
- **`getSpeed()` overrides.** Vanilla reads `mob.getSpeed()` when a mob travels and when its navigation checks whether it
  is stuck or its path has timed out, so a mod mob that overrides it (F&F's crab and penguin) needs it in both places.
- **Unseeded randoms.** F&F draws some sound pitches, and the iceologer's ice chunk its timing, from its own
  `java.util.Random`. No two servers agree on those, Fabric included; the harness masks the pitches.
- **Mods' advancement triggers.** A trigger type outside `minecraft` loads as unfired unless `calcite-advancements`
  knows it; F&F's three are ported with the mobs that fire them.
- **Tracker phase between steps.** A server's entity tracker keeps counting its update interval while the game is
  frozen, so a mob still moving when a stepped run ends is sent a tick or two apart by two servers. Hide its moves for
  that stretch and compare its place from data.
- **Registered memories.** Java's `Brain.checkMemory` finds an unregistered memory neither present nor absent, and a
  mod registers its brain's `MEMORY_MODULES` up front. Calcite registers what tasks and sensors name, so a mod's brain
  passes its list to `Brain::build_remembering`. Otherwise an activity that asks after a memory nothing names never
  starts (F&F's `glare_is_idle`).
- **Shared Java objects.** A mod that keeps the object the navigation follows (F&F's glare caches its `Path`) sees it
  move on with the navigation. A Rust copy has to be brought up to date where Java's object would change.
- **Overridden getters that are saved.** A mod that works out `canPickUpLoot()` (F&F's glare) saves the result, not the
  field it loaded.
- **Empty `checkFallDamage`.** A flying mod mob that overrides it with nothing never resets its fall distance on
  landing (`Physique::ignoring_falls`).
- **Mixins on vanilla goals.** A mod can change a vanilla goal for every mob that has it (F&F's `TemptGoalMixin`).
  Such a change goes into `calcite_ai`'s goal itself. What it needs from the world comes through a `MobView` method
  that does nothing in a vanilla build (`luring_mobs`).
- **Mixins on worldgen.** A mod's draws inside a vanilla structure piece shift every later piece in the chunk. The
  structures crate takes a hook the server sets at startup (`LIBRARY_TUFF_GOLEM_BOOK`). Without the mod the hook is
  unset and nothing is drawn.
- **Java casts.** `(int)` truncates toward zero, not down: F&F's golems aim a block off from homes with a negative
  coordinate, and the port keeps that.

## Found while porting the barnacle (2026-12-23)

- **Fixed-range sounds.** A mod can register a sound event with a fixed range (`SoundEvent.createFixedRangeEvent`);
  vanilla 26.4.1 registers none. Such a sound reaches players within its range whatever its volume. Calcite took the
  range from volume for every registered event; a port now names its fixed ranges at start
  (`crate::game::fix_sound_range`), and `event_packet` uses them.
- **`getTargetFromBrain` checks its target.** In 26.4 it passes the memory through `asValidTarget`: a creative or
  spectator player, or anything the mob may not attack (a target that just died among them), is no target. A mod's
  brain mob that overrides `getTarget` this way joins `targeting::targets_from_brain`, and reads it through
  `checked_target`.
- **Scenes with players in them.** Players tick while the game is frozen, in real time: a scene that puts a player
  under water needs water breathing, and one that hurts a player turns off `natural_health_regeneration`, or the
  servers drown and heal it on the wall clock.
- **Water placed by a scene.** Both servers save chunks eagerly on a wall-clock cooldown, and running a scheduled tick
  doesn't make a chunk unsaved. A chunk saved between `fill … water` and the water's first tick keeps the tick on disk
  on one server and not the other: scenes fill water `strict`, which schedules no ticks.


## Found while porting the iceologer (2026-12-23)

- **Values a constructor defines.** An entity whose `defineSynchedData` draws its defaults (the ice chunk's fall and
  idle times) sends them in no data packet when it is added: they are its defined values, not changes. Calcite's port
  sets them with `SynchedData::redefine`, not `set`.
- **A mod's own static random.** F&F draws pitches and the ice chunk's times from one `java.util.Random` that nothing
  seeds. A seeded scene reseeds it with 0 as the game freezes, on both servers (`reseed_mod_randoms` here, the agent's
  `reseedModRandoms` there), so the two draw alike as long as they draw in the same order.
- **A mixin that adds enum values.** F&F's `AddCustomRaidMemberMixin` appends two `RaiderType`s. A `switch` over the
  enum sends added values to `default`, so `getPotentialBonusSpawns` gives them 0 and draws nothing.
- **Entities that are no mob.** A mod's plain entity (the ice chunk) is a `Behavior::Fnf` arm, with what it does to
  others as `Effect::Fnf`, applied by `game/entities/fnf_effects.rs`.

## Found while porting the mauler (2026-12-23)

- **Draws before the agent seeds.** The parity agent seeds an entity's random when `Entity.<init>` returns, after
  `defineSynchedData`: a draw there (the mauler's first burrowing wait) is unseeded on Fabric. Calcite draws it from a
  random of its own so the seeded stream stays in step, and the scene drops the slot and masks the saved key.
- **Goals that read what they just set.** A goal's entity data reaches the entity only after the mob's turn
  (`MobCtx::synched`); a later goal in the same tick that reads it must see the new value, so the port keeps it beside.
- **`data get … attributes` is not ordered like Java.** Java lists a mob's attributes in identity-hash order; Calcite
  in registry order. The harness sorts attribute packets, but not command replies: scenes ask for one attribute by
  path (`attributes[{id:"…"}].base`). `/attribute … get` replies carry the entity's uuid unmasked.

## Found while porting the wildfire (2026-12-23)

- **A mod's projectile on a vanilla type.** F&F's shield debris is its own class built on `EntityType.SMALL_FIREBALL`:
  the wire and the save say small fireball, so a reload makes it a vanilla one. Calcite keeps the difference as a
  flag no save carries.
- **Walk animations on the server.** In 26.4 `calculateEntityAnimation` runs on the client only, so a server's
  `walkAnimation.isMoving()` is always false: the wildfire's ground-particle draw happens every tick.
- **Sound names.** A mod's sound event names don't always follow its constant names (`ENTITY_WILDFIRE_SHIELD_DEBRIS_IMPACT`
  is `entity.shield_debris.impact`); Calcite panics on an unknown name, so check `FriendsAndFoesSoundEvents`.

## Found while porting the totems (2026-12-23)

- **Spawning inside a player's hurt.** Java runs F&F's totem at the head of `hurtServer`, so its mannequins pair with
  the player before the hurt's own packets. A game-side signal after the player's turn comes too late; the player's turn
  has to build the entities, pair them to the player itself and hand them over with `Signal::Spawned`, as dropped items
  do. What the totem needs from the world (the mobs after the player, the hard boxes to land among) is gathered with the
  hurt's teleport facts, while a totem of illusion is in hand.
- **`Player.getVoicePitch()` is 1.** Players override the living entity's random voice pitch, so a mod's
  `player.playSound(..., player.getVoicePitch())` draws nothing from the player's random.
- **`ServerPlayer.teleportTo` keeps all motion.** Its relatives are `DELTA` and `ROTATION`, and `DELTA` includes
  `ROTATE_DELTA`. Calcite's chorus fruit teleport sends delta x, y and z only; its packet's flags differ from vanilla's
  by that bit.
- **Game time isn't shared.** The two servers' game times differ, so anything timed by `gameTime % n` (a beacon's
  effects, every 80 ticks) lands on different ticks; ask for an effect's id and amplifier, not its time left.

## Found while porting the zombie horse trap (2026-12-23)

- **A goal that seats a rider inside the mount's `aiStep`.** Java's trap goals (vanilla's skeleton one and F&F's
  zombie one) seat the first rider during the horse's own `aiStep`, so the rest of it sees a ridden horse and skips the
  grazing roll (`!isVehicle() && random.nextInt(300) == 0`). Calcite seats riders after the tick; the trap now marks
  the horse `seating` for the rest of that tick. This fixes vanilla's skeleton trap too.
- **Thunder takes time.** `/weather thunder` raises the thunder level by 0.01 a tick, and `isThundering` needs more
  than 0.9: a scene needs about 100 ticks before anything that runs only in thunderstorms does.
- **Enchanted mob gear in packets.** A mob's gear enchanted twice goes out in Java's hash order of the enchantments,
  which no two runs share; mask the equipment packets (`mask_equipment`) and ask for item ids instead.
- **Dying mobs still move.** Killed mobs slide and step for their 20 ticks of dying; step sounds can then fall either
  side of a tick boundary. Stop them first (`NoAI`, `Motion` zero, or `Silent`).

## Found while porting F&F's config switches (2026-12-23)

- **A config per group.** `friendsandfoes::configure` writes `config/friendsandfoes.json` into a group's run folder
  before either server starts; both read it from there (Gson and Calcite both read a partial file over the defaults).
- **Recipes are a registry in 26.4.** A mod that drops recipes from `RecipeManager`'s map leaves them in the
  registry: commands still name them, while crafting, displays, rewards and saved books don't see them.

## Found while porting Simple Voice Chat (2026-12-24)

- **Fabric API 0.170.1 merges aliased tags.** Simple Voice Chat 2.6.28+26.4.1 breaks `fabric-api < 0.169.5+26.4.1`, so
  its modpack runs 0.170.1. Its Convention Tags (4.12.6) moved the tag alias groups from `fabric/tag_aliases/` to
  `fabric/tag_alias/`, the folder `fabric-tag-api-v1`'s `TagAliasLoader` reads; 4.12.5 in 0.169.4 used the old name, so
  no alias applied there. Now `c:natural_logs/overworld` and `minecraft:overworld_natural_logs` (and 26 other pairs, for
  blocks and items) hold the same entries, so vanilla's tag gets `bamboo_block`. `MappedRegistryMixin` collects a
  group's entries in an identity hash set, so their order changes from run to run. A modpack build applies the groups
  after building each registry's tags (`apply_tag_aliases` in `game/packs/tags.rs`), and the parity client compares the
  entries of aliased tags sorted (`fabric::aliased_tag`).
- **Text keys that share a hash bucket.** `"text"` and `"bold"` fall in the same bucket of a 16-slot `HashMap`, so a
  compound keeps them in the order the codec wrote them: the contents' keys, then `extra`, then the style's. Mod texts
  now go to NBT in that order (`CODEC_ORDER` in `game/mods/mod.rs`); the JSON map they come from is sorted by key.
- **Hover UUIDs.** `show_entity` hovers carry the UUID as an int array (`UUIDUtil.CODEC`), not a list of ints.
- **Packets that hold mutable state.** The mod's `PlayerStatePacket` keeps the `PlayerState` object and is encoded when
  Netty writes it, so states changed several times in one batch all go out as the last one. Calcite encodes at once; a
  scene sends a burst of one state.
- **Threads of a mod's own.** The voice server reads datagrams on `VoiceChatServerThread` and answers on
  `VoiceChatPacketProcessingThread`, sending game packets from there as Netty allows. `ctx.remote()` gives a mod's
  threads the same: payloads and overlay lines at once, chat when the server thread is free, and logging under the
  thread's name, which the console check compares on its own (`Thread::Voice`).
- **Two servers, one machine.** Every Fabric group's config asks the voice server for a free port (`port=0`), and the
  parity client reads the port from the secret.
- **The order of `minecraft:register`.** Fabric API puts global receivers in `GlobalReceiverRegistry`'s `HashMap` in
  the order mods register them, copies that map into the connection's own, adds what mods register at
  `ServerPlayConnectionEvents.INIT` (Shulker Box Tooltip does), and lists `new HashSet<>(keySet())`. Voice Chat's
  channels share hash buckets with Shulker Box Tooltip's, so the stages matter; Calcite had sorted the channels by name
  into one set, which matched only by chance. Mods now say which receivers are per connection
  (`on_connection_payload`).
- **A Chunky scene flake.** A command block on grass for a few ticks can have the grass under it turned to dirt by a
  random tick on one server only; the scene holds random ticks meanwhile.
- **Locator bar after a teleport.** `teleportSetPosition` moves a teleported player before the position packet goes
  out, and `setPosRaw` updates waypoints, so a waypoint the move brings back comes before the position. Calcite sent it
  after; fixed for `/tp` and `/teleport` (`waypoints_before_teleport`), with the `waypoint-teleports` vanilla group; the voice chat scenes no longer turn the locator bar off.

## Upstream's shortcuts, and what the mods need of them (2026-12-30)

Upstream's commit `4a00e79a` skips work that can't change anything in vanilla. Some of it can with mods, so check these
places again whenever upstream changes them:

- **A short tick for common mobs** (`entities/mob/plain/`, `entities/resting.rs`). `suits` in `plain/mod.rs` decides who
  gets it. A mob that wears an accessory or any gear from a mod has the whole tick instead (`aether::worn::acts_on`), for
  Aether sets, accessories and crystalite armour all act from the end of it. A mob of a mod's own is never "plain".
  Whatever a mod adds to the end of every mob's tick has to be looked for in `suits` too.
- **A mob's new size** (`resize.rs`). The short tick uses `refit_if_changed` where the whole one does, or a new `scale`
  counts before the tick is over.
- **Mobs on their own** (`roams_alone` in `entities/tick.rs`) skip what looks after riders and vehicles. The Aether's mobs
  never count as such.
- **Navigation at rest** (`is_idle` and `tick_idle` in `navigation/follow.rs`). A climber without a path still heads for its
  target, so this must go by `kind.base()`: Friends & Foes' crab has a climbing navigation of its own.
- **Random ticks for many chunks at once** (`random_ticks/plans.rs`). While Friends & Foes' zombie horse trap may roll,
  each chunk gets its turn in order (`tick_planned_chunks_one_by_one`). The quiet turf of `surface.rs` goes by the
  `Spreading` rule alone, so a mod's grass needs a rule of its own if it does anything but spread.
- **Spawning by what is known of a chunk** (`spawning/packs.rs`, `seen.rs`). The illusioner's swap, the swet cape and
  Better End's rules that count entities hang in `packs.rs` now.
- **Ground rules written out per biome** (`material/program.rs`). World Weaver's `Switch` is an op with a table of jumps.
  Its rough noise draws its luck in order, so a block it is asked about can't be skipped.
- **Remembered carver starts** (`carver/starts.rs`). The End's round caves draw their place and size there, and its
  tunnels are carved only by the chunk they start in.
- **Tiles and cells of noise** (`sampler/tiles.rs`, `sampler/cells/`). A node they don't know is sampled the ordinary way,
  which is what Better End's islands get.

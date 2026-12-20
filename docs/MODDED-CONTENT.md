# Modded content on Calcite

How Calcite runs mods that add blocks and items, and the facts that rest on, taken from decompiled jars on 2026-12-20. The jars are Copper Rails 1.1.0 and
Fabric API 0.169.4+26.4.1 (`fabric-registry-sync-v0` 8.1.14, `fabric-networking-api-v1` 6.4.10). All of them target
Minecraft 26.4, the version Calcite reproduces: Clumps requires exactly `26.4`, and Fabric API requires `~26.4`.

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
3. **Datapacks:** a mod's recipes, loot tables and tags come from its jar on Fabric. Give each content mod's jar to
   `tools/mod-datapack.sh <jar> <world>`. Tags matter: minecarts only ride blocks in `#rails`, for instance.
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
the registry's entries, vanilla ones included, as `id → raw id`. If no registry qualifies, nothing is sent.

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
4. **Common packets** (optional): `c:version` and `c:register` run only if the client registered those channels. They
   negotiate play-phase channels. A server that skips them is still accepted.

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
  - `max_speed` in `crates/server/src/game/entities/minecart/tick.rs:212` (old behaviour) and in
    `crates/server/src/game/entities/minecart/new_track.rs:62` (new behaviour)
  - the old behaviour's push uses `POWER_BOOST` (`track.rs:19`)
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
- **Data:** the datapack from `tools/mod-datapack.sh` loads, with its loot tables and `#rails` tags.
- **Tests:** `crates/server/tests/mods.rs` covers the sync, the refusal, the blocks, `/copperrails` and the race when
  built with a modpack that has Copper Rails, and skips that test otherwise.

What the pilot taught, for the next content mod:

- Copper Rails needed no Rust for its blocks: their behaviour came from the vanilla classes they extend. Only Mixins and
  the mod's own code needed porting.
- Vanilla code that names a block is where modded blocks fall through. Copper Rails needed `block_behaves_like` in
  three minecart checks; a mod with more Mixins needs more of these.
- A mod's data is part of its behaviour: without the `#rails` tag from its jar, carts would not ride copper rails at all.
- Commands the Fabric server registers end up in its extracted command tree, so that one extractor runs on the plain
  game.


# Distant Horizons: server side on Calcite

The plan for porting Distant Horizons' server side (`mods/distant_horizons`). Started 2026-12-24, when Paul asked for the
port; it replaces the outline from 2026-12-20.

## Target

- **Version:** Distant Horizons 3.5.0 for 26.4.1 (`DistantHorizons-3.5.0-26.4.1-fabric-neoforge.jar`, released
  2026-12-24), network protocol 17. Clients on 26.4.1 install that build; 3.4.1 was for 26.4.
- **Licence:** LGPL-3. Adapting it is allowed, unlike the All-Rights-Reserved mods. The source is public: core and main
  repositories on GitLab, tag `3.5.0` (core `2070b08`, main `8c36bea`). Read the source, not decompiled classes.
- **Reference:** DH runs on a dedicated Fabric server as well as on clients (`FabricServerProxy`, entrypoint `server`),
  so a Fabric 26.4.1 server with Fabric API 0.170.1 and DH is the parity reference, in `.modpacks/dh`.

## Scope

Paul decided on 2026-12-20: serve LODs for the existing world, rebuild them when chunks change, no generation of
unvisited terrain. In DH's terms:

- **In:** everything a DH server does except generating chunks that were never generated: the session handshake,
  level keys, the LOD data built from chunks as they load and save, LODs for chunks already saved on disk (DH's
  generator reads those from the region files before it would generate), storage in DH's own SQLite file, responses,
  split payloads and bandwidth limits, sync on load, real-time updates, the config file and the server's chat commands.
- **Out:** DH's distant generation of chunks that do not exist yet (`DhRoughSurfaceGenerator`, `DhChunkGenerator`,
  `DhLightingEngine` for generated chunks, about 15,000 lines), and everything client-only (rendering, client storage).
  A section whose chunks were never generated gets what DH sends when it cannot generate.

## Facts so far (DH 3.5.0)

- **Channel:** `distant_horizons:msg`, play only, registered as a serverbound and (on dedicated servers) clientbound
  payload type (`FabricServerProxy`, `CommonPacketPayload`).
- **Framing** (`AbstractPluginPacketSender`): a short protocol version (17; anything else becomes
  `IncompatibleMessageInternalEvent`, answered with `CloseReasonMessage("Incompatible protocol version")` and the
  session closed), an unsigned short message id, the message, and no bytes left over. A decode failure logs three
  errors (`Failed to decode message`, the buffer, its hex) and becomes `ProtocolErrorInternalEvent`, answered with
  `CloseReasonMessage("Internal error on other side")`.
- **Message ids** (`MessageRegistry`, from 1): CloseReason, LevelInit, RequestLevelInit, SessionConfig, Cancel,
  Exception, FullDataSourceRequest, FullDataSourceResponse, FullDataPartialUpdate, FullDataSplit. CodecCrash only in dev
  builds.
- **Trackable messages** (`AbstractTrackableMessage`) start with an int: the low 32 bits of `futureId` (request id,
  bit 31 set when the server created it). A response copies the request's id.
- **Encodings** (`INetworkObject`): optional = boolean then value; string = unsigned short byte length then UTF-8;
  collection = int count then items; enums = byte ordinal.
- **Sessions** (`ServerPlayerStateManager`, `ServerPlayerState`, `NetworkSession`): a player's state is made on join
  (Fabric `JOIN`) and closed on disconnect. Messages that arrive before are queued. A session is ready once the
  client's `SessionConfigMessage` arrived; the server answers with its own constrained config. `RequestLevelInit`
  answers `LevelInit(dimension, serverKey, levelKey)` while `sendLevelKeys` is on.
- **Requests** (`AbstractDhServerLevel.registerNetworkHandlers`, `FullDataSourceRequestHandler`): a request without a
  client timestamp is a generation request (range checks against `maxGenerationRequestDistance` and the generation
  bounds, then `SectionRequiresSplittingException` for detail levels above 6 unless surface generation or
  `savedLodsOnly`), with one a sync-on-load request (`maxSyncOnLoadRequestDistance`). Both are rate limited per player
  and level. `Cancel` drops a queued request.
- **Payloads** (`FullDataPayload`, `FullDataPayloadSender`): the data source's DTO is encoded once, sent ahead in
  `FullDataSplit` pieces (`bufferId`, length, bytes, `isFirst`) within the player's and the shared bandwidth limits,
  then referenced by `dtoBufferId` with the beacon beams.
- **Data:** `FullDataSourceV2` per section position (detail level 6 = 64×64 columns of 4×4 chunks), built from chunks
  by `LodDataBuilder`, encoded by `FullDataSourceV2DTO`, compressed with Zstandard blocks by default
  (`EDhApiDataCompressionMode`: 0 none, 1 LZ4, 4 Z_STD_BLOCK, 2 Z_STD_STREAM (old), 3 LZMA2). Ids map to biome and
  block-state strings (`FullDataPointIdMap`).
- **Storage:** `<level folder>/data/DistantHorizons.sqlite` (`ISaveStructure.DATABASE_NAME`), with `FullDataSourceV2Repo`,
  `BeaconBeamRepo` and `ChunkHashRepo`, migrated by `DatabaseUpdater`. Keeping DH's schema lets a world move between
  Fabric and Calcite with its LODs.
- **Game hooks:** server starting and stopped, level load and unload, `ServerChunkEvents.CHUNK_LOAD`, player join and
  disconnect, the payload receiver, and Mixins: `ChunkMap.save` (rebuild on save), the player's dimension change
  destination (`teleport`, `setServerLevel`), and generator internals (out of scope).
- **Updates** (`AbstractDhServerLevel.updateDataSourcesAsync`): a changed data source goes to every ready player in the
  level with real-time updates on, within `getMaxUpdateDistanceRadius`, as `FullDataPartialUpdate`.
- **Config:** `config/DistantHorizons.toml` (night-config), with a `server` section (level keys, rate limits, request
  distances, `savedLodsOnly`, real-time updates, sync on load, bandwidth limits) and the common sections the server
  reads (generator plan and bounds, data compression, logging). Entries with a chat command name are server commands.
- **Crates:** Zstandard, LZ4, LZMA2 and SQLite need new dependencies (`zstd`, `lz4_flex`, an LZMA2 crate, `rusqlite`
  with bundled SQLite); crates.io is reachable.

## Milestones

1. **Reference and handshake.** `.modpacks/dh` (Fabric API 0.170.1 + DH 3.5.0). A parity client that speaks the
   protocol. The mod: channel, framing, every message's codec, sessions, session config (encode, constrain, answer),
   level init, close reasons, protocol errors, incompatible versions. A `distant-horizons` parity group for the
   handshake.
2. **LOD data.** `FullDataSourceV2` and its id map, `LodDataBuilder` from Calcite chunks (with what it needs from the
   game: block states, biomes, light, heights), lower detail levels, the DTO with all four compressors, beacon beams.
   Unit tests against DH's own encoding (a Java harness decoding Calcite's bytes with DH's classes).
3. **Storage and serving.** The SQLite repos with DH's schema and migrations, chunk load and save hooks (mod API),
   LODs from saved chunks for generation requests, responses, splits, bandwidth limits, rate limits, cancels,
   exceptions, sync on load. Parity groups that request sections and compare the decoded data.
4. **Real-time updates and dimensions.** Partial updates on chunk save within the update radius, dimension changes,
   players leaving.
5. **Config and commands.** `DistantHorizons.toml` read and rewritten as DH writes it, the server's chat commands,
   DH's console lines. Config parity groups.
6. **With the other mods.** Add DH to `.modpacks/serverside`, run all Fabric groups together; record in the docs.

Each milestone ends with its parity groups passing and a commit.

## Progress

- **Milestone 1, done 2026-12-24.** `mods/distant_horizons` (`protocol.rs`, `config.rs`, `lib.rs`), the
  `distant-horizons` group against `.modpacks/dh`, transcripts and console included. Found on the way:
  - DH logs `Player [X] joined.` at `JOIN` (before the join message) and `Player [X] disconnected.` from the Netty
    thread, where Fabric fires `DISCONNECT`; decode failures also log there, with the exception and Netty's buffer
    description (`AdaptivePoolingAllocator$AdaptiveByteBuf(ridx: 22, …)`, the payload starting after the packet id and
    channel name).
  - A `RequestLevelInit` for a level that does not exist throws a `NullPointerException` in the handler: two errors,
    and the session closes with no close reason, so the player's later messages are ignored.
  - At shutdown, after the level saves: `Closed DHLevel for [Wrapped{ServerLevel[world]@<dimension>}].` per level,
    `Closed DhWorld of type [SERVER_ONLY].` twice, `Shutting down PriorityTaskPicker thread pool...`,
    `Closing all [3] databases...`. With a generator plan, the world generation queues log too (out of scope).
  - Calcite named Netty threads `NIO` on macOS where vanilla's native transport uses `Kqueue`; fixed in `log.rs`.
    Calcite also logged the join message before the mods' `JOIN`; it now logs it after, as vanilla does.
  - The parity client cannot follow a dimension change in a party scene; scenes stay in one dimension.

- **Milestones 2 and 3 (most of 3), 2026-12-24.** The LOD pipeline and serving, checked together by the
  `distant-horizons-lods` group: both servers build the LODs of the chunks around spawn, carry them up to the root, and
  answer 36 requests (16 detail-6 sections, parents to detail 12, a newer client copy, a section nobody loaded, one too
  far away, a generation request); the decoded sections (checksum, id map, per-chunk digests of every data point,
  generation steps, compression modes, flags) match. The mod: `pos.rs` (`DhSectionPos`, `FullDataPointUtil`),
  `blocks.rs` (the wrappers' serial strings, opacity, solid, liquid, full-block and beacon rules), `chunk.rs`
  (`ChunkWrapper`: DH's height maps, the block-biome hash, light storage, beacons), `light.rs` (DH's block light),
  `source.rs` (`FullDataSourceV2`, the id map, merges with both neighbours of a detail level, occlusion culling, sky
  light baking, `LodDataBuilder`), `dto.rs` (the DTO and all four compressors), `repo.rs` (DH's SQLite schema and
  update scripts), `level.rs` (the chunk queue with its debounce and hash check, the delayed save caches, the updater,
  the propagator, request handling), `sender.rs` (splits, bandwidth, Guava-style rate limiters). Mod API:
  `on_chunk_load`, `on_chunk_save` with frozen `ChunkSnapshot`s, `block_states`, `biome_names`, `has_sky_light`,
  `level_bounds`. Found on the way:
  - `BLOCK_FULLY_OPAQUE` is 16, not 15, which the sky light and occlusion rules multiply by.
  - Thirteen enum properties print their Java constant names in DH's strings (`toString` not overridden):
    `{face:WALL}`, chest `{type:LEFT}`, `{mode:SAVE}` for structure blocks but `{mode:compare}` for comparators, and so
    on, checked against every block state of 26.4.1.
  - DH compares a section's old and new data points before remapping them, across two id maps; a map read from storage
    has no lookup, so a merge appends its pairs again and the clean-up pass removes them. The stored order is always
    the order ids first appear in a scan of the columns.
  - The stored checksum is the hash from before the sky light is baked; a served section's is computed after.
  - Fabric logs fourteen `Running SQL update script` lines and `No migration necessary.` per new database at startup;
    vanilla's level order comes from the dimension registry and changes between runs, so the harness sorts DH's
    per-level shutdown lines as it sorts `Saving chunks for level`.
  - Generation requests with the generator on and `savedLodsOnly` off wait for a fully generated section, refused
    with `SectionRequiresSplittingException` above detail 6: what DH does when it has no generator to run.
- **Milestone 4, 2026-12-24.** Real-time updates, checked by the `distant-horizons-updates` group: a glowstone and a
  beacon under red glass go in while updates are off, then one changed block sends one `FullDataPartialUpdate` to the
  player with updates on (the beam included, its red tint as DH mixes it), and the stored section and its parent match
  Fabric with DH's block light around the glowstone. Dimensions need nothing more: DH's only hook (`MixinServerPlayer`)
  makes a player's level the destination during a teleport; requests name their level by key, and partial updates go
  to the players in that level. Found on the way:
  - Whether the first update after a beacon appears lists its beam is a race on Fabric: DH's cleanup thread visits its
    save caches in identity-hash order, and the section's update is asynchronous; Calcite saves the section, then the
    beams. The scene lets the beam reach the database before updates come on.
  - A beacon chimes every 80 ticks to players within 16 blocks, which keeps a parity step from going quiet; the scene's
    beacon stands 56 blocks away.
- **Milestone 3 finished, 2026-12-24.** LODs from chunks on disk, checked by the `distant-horizons-saved` group (the
  chunk generator on, `PRE_EXISTING_ONLY`): the player leaves spawn so the chunks generated short of full around it
  are saved, then nine generation requests read them back; the sections match Fabric, including one with no chunk on
  disk at all. Calcite runs every generator mode and plan as `PRE_EXISTING_ONLY`, since it generates nothing; a section
  above detail 6 that is not fully generated is refused as needing splitting, which brings the client down to detail 6.
  Mod API: `saved_chunks` (`SavedChunks::read`, through the chunk IO thread so a pending save counts, any status;
  `SavedChunks::biomes_only`). What DH does, found on the way:
  - `DhChunkGenerator` reads each chunk of the 4 by 4 event through `IOWorker.load` and its own NBT parser
    (`ChunkCompoundTagParser`), whatever the chunk's status; a chunk that fails, has no `block_states`, or shows no
    blocks in DH's height maps becomes an empty proto chunk.
  - In `PRE_EXISTING_ONLY` it then runs the biome steps on those empty proto chunks and on the 8-chunk border, so a
    chunk that was never generated gives air with real biomes (`SavedChunks::biomes_only`, from the level's generator
    without saving anything), and the border is air whatever is saved there.
  - The branch that would use the saved Minecraft light never runs (every chunk is already in the map it checks), so DH
    bakes its own block light. It bakes the whole region on shared wrappers; as light reaches 14 blocks at most, the
    only trace of that is in the light sources' own cells, which a later neighbour's bake resets to their emission.
  - The result goes straight to the updater (no real-time update), the chunks' hashes are saved, and the waiting
    requests are answered with what the section then holds.
  - With generation on, DH logs its world generation queue per level half a second after start, from
    `DH-Request Module Ticker [<dimension>] Thread[0]`, and six closing lines before each `Closed DHLevel`; the rough
    surface generator's density check line (`No caveless density candidates found…`) is left out, and the harness
    drops it, as Calcite does not run that generator. The harness compares DH's own threads apart, each thread in
    order.

- **Milestone 5, the config file, 2026-12-24.** `config_file.rs` writes `DistantHorizons.toml` as DH does, checked by the
  `distant-horizons` group, which now compares both servers' rewritten files line by line. night-config keeps each
  table in a Java `HashMap`: keys by bucket (`String.hashCode`, spread, masked to the capacity the table grew to), ties
  in insertion order, plain values before tables, a table's header only where it has plain values. Keys go in as the
  file lists them, then DH's missing entries in registration order (`config/entries.txt`, the fields of `Config.java`
  walked depth first through each `ConfigCategory` to its destination), then `_version`. Comments and defaults come
  from `config/DistantHorizons.default.toml`, except the thread count, which is half the processors. A file without
  `_version` counts as current: DH's version read throws inside a catch that ignores it.

- **Milestone 5, the commands, 2026-12-24.** `/dh` (`commands.rs`, `pregen.rs`), checked by the
  `distant-horizons-commands` group: an operator makes another player level 4, whose commands packet then carries the
  `/dh` tree; `help`, entry descriptions, thirteen sets and gets, `pregen status` and `stop`; the session configs sent
  again, the world generation queue started when the plan turns on, the thread preset applied three seconds later, and
  both servers' config files at the end. Mod API: `ArgType::ColumnPos`. Found on the way:
  - The config commands follow DH's registration order (`Config.Client.Advanced` lists the categories: world generator,
    server, LOD building, threading, logging), with the thread preset first; it is `ONLY_IN_GUI`, so never written to
    the file, BALANCED or CUSTOM by the thread settings at startup.
  - Setting an entry the session config follows sends every player their session config again, in join order, also
    those whose client never sent its own.
  - A level's key is fixed when DH wraps the level, and a player's server key when they join: changing
    `levelKeys.prefix` or `levelKeys.serverKey` shows only after a restart or a rejoin.
  - `pregen` reads each section of its spiral from disk unless it is fully generated; with generation off, DH's missing
    queue leaves each such section pending for the two-minute expiry, with a warning. Its status line depends on timing,
    so only `status` and `stop` without a run are compared. `/dh debug` lists the Java side's thread pools and object
    pools; Calcite's shows the version, the levels and the pregen status.

- **Milestone 6, with the other mods, 2026-12-24.** `.modpacks/serverside` holds DH 3.5.0 as well (12 jars, extracted
  again: only `fabric/play_channels.txt` gained `distant_horizons:msg`; the pack without DH is kept as
  `.modpacks/serverside-nodh`), and every Fabric group's servers get DH's test config, as for Xaero's maps and Voice Chat.
  The first run of all 35 Fabric groups together found what only the combination shows:
  - `/dh` came before `/voicechat` in the command tree. Fabric Loader runs every mod's `main` entrypoint before any
    `server` one, and DH starts from `server` (as do XaeroLib and Xaero's maps), so it registers its commands and
    listeners after Voice Chat. `crates/mods` now lists each mod with its original's entrypoint and runs the `main`
    ones first, each phase by id.
  - DH's Chunky support (`AbstractChunkyAccessor`, `chunky.rs`): from the first chunk update on, each
    `GenerationProgressEvent` notes the time and, unless an API value is set, logs `Chunky running. Disabling DH world
    gen...` on Chunky's thread and sets `generatorPlan`'s API value to `DISABLED`, which `get` returns over the file's:
    every player gets their session config again, and the generation queues stop. The `DH-Chunky Timeout Handler`
    thread looks every second and, once Chunky has been quiet for two seconds, logs `Chunky no longer running.
    Re-enabling DH world gen...` and clears the value, which sends the session configs again. `/dh config
    generation.plan` shows the API value while it is set. Mod API: signals between mods (`Ctx::signal`,
    `Registrar::on_signal`), which Chunky's port sends for each progress event (`chunky:generation_progress`), and
    `Registrar::mod_loaded`, for DH's startup lines (`Registered mod compatibility accessor for: [chunky].`).
  - That put Chunky's timing in the comparison, and with it a gap in Chunky's port: it waited for the rate limit before
    each chunk of its walk, those it skips included, so 49 chunks already on disk took two and a half seconds at
    `/chunky limit 20` where Chunky takes a fraction of one: only chunks it has to look at wait, and once the first
    region file is read the rest are known generated. The port now holds such a chunk as Chunky's walk blocks on it,
    and a chunk it looked at counts as loaded and gives back its rate window, as on Fabric.
  - DH logs `Player [X] disconnected.` from Fabric's `DISCONNECT`, which runs on the player's Netty thread or on the
    server thread, whichever notices the closed connection first; the harness compares that line whatever thread logs it.
  Then all 35 Fabric groups pass together on `.modpacks/serverside` (2,149 s), the five `distant-horizons` groups on
  `.modpacks/dh` and `chunky` on `.modpacks/chunky`.

## Notes for milestone 5

- **The file.** DH loads `config/DistantHorizons.toml` with night-config and always writes it back whole
  (`ConfigFileHandler.loadFromFile`, then `save`): every entry, client ones included, each with its comment, keys in
  Java `HashMap` order (by key hash, not declaration order). The order depends only on the keys, so a file DH 3.5.0
  wrote from scratch on Fabric is the template: `mods/distant_horizons/config/DistantHorizons.default.toml` (taken
  2026-12-24 from a throwaway Fabric server with `.modpacks/dh`); only the values change. `serverId` is random when
  missing. A file with `_version` below 6 is deleted and made again with a warning; a newer one only warns.
- **Values are not clamped** (`ConfigEntry.get` returns what was loaded; the range only bounds the command
  argument); a value of the wrong type logs an error and takes the default; enums read by name, ignoring case.
- **`/dh`** needs permission level 4 (`Permissions.COMMANDS_OWNER`): `help` (a fixed text), `debug`
  (`F3Screen.addStringToDisplay`), `config <name> [value]` for the 28 entries with a chat command name, and
  `pregen status|start <dimension> <x> <z> <chunkRadius>|stop` (generation: what Calcite answers is to decide).
  `config <name>` describes the entry (comment, file name, category, value); `config <name> <value>` sets it, saves the
  file and answers `Changed the value of [name] to [value]` to the source and the other operators. Enum entries take
  one literal per selectable value (not `@DisallowSelectingViaConfigGui`); integers and doubles take a bounded
  argument; strings `string()`. Setting a value fires the entry's listeners: the session config goes again to every
  player (`SessionConfig.AnyChangeListener`), and a generator plan change starts or stops the world generation queue.
- The 28 entries, in source order: `common.threadPreset`, `generation.plan`, `generation.chunkMode`,
  `generation.logInterval` (1 to 14,400), `generation.bounds.centerChunk.x` and `.z`, `generation.bounds.radiusInChunks`
  (0 up), `threading.numberOfThreads` (1 to the processors), `threading.threadRunTimeRatio` (0.01 to 1), six
  `logging.*` levels, `levelKeys.send`, `levelKeys.serverKey`, `levelKeys.prefix`, `generation.requestRateLimit` (1 to
  100), `generation.maxRequestDistance` (256 to 4,096), `generation.savedLodsOnly`, `realTimeUpdates.enable`,
  `realTimeUpdates.playerDistance` (32 to 4,096), `syncOnLoad.enable`, `syncOnLoad.rateLimit` (1 to 100),
  `syncOnLoad.maxRequestDistance` (256 to 4,096), `common.playerBandwidthLimit` (0 to 1,000,000),
  `common.globalBandwidthLimit` (0 to 10,000,000).
- Testing the commands needs a level-4 player: the parity Operator is level 3 and can `/op` another player, who gets
  level 4 and with it the `/dh` tree in the commands packet.


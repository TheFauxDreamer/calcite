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

## Notes for milestone 2

- `FullDataPointUtil`: id 32 bits (masked to 31), height 12, relative min Y 12, sky light 4, block light 4, from bit 0.
- `FullDataPointIdMap.serialize`: int count, then each `BlockBiomeWrapperPair.serialize()` with `writeUTF`; pairs join
  the biome and block-state strings with `_DH-BSW_`; block states use `_STATE_` (and `_EXTRA_`), air is `AIR`
  (`BlockStateWrapper`, about 1,600 lines, with the opacity, solid and liquid rules the builder needs).
- `LodDataBuilder.createFromChunk`: columns top down from the non-air heightmap, one data point per run of the same
  biome and block state, the light from one block above, single blocks kept for non-solid, non-liquid, see-through
  blocks; `worldCompression` (default `VISUALLY_EQUAL`) then drops what cannot be seen.
- Lighting: DH bakes its own block light per chunk with its neighbours (`ChunkUpdateQueueManager`,
  `DhLightingEngine.bakeChunkBlockLighting`) and its sky light per data source (`FullDataUpdaterV2`,
  `bakeDataSourceSkyLight`): `DhLightingEngine` (about 930 lines) is needed.
- Chunks come from `CHUNK_LOAD`, `ChunkMap.save` and, for sections nobody loaded, the region files
  (`ChunkFileReader`, `ChunkCompoundTagParser`): reading saved chunk NBT covers all three.

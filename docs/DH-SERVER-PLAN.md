# Distant Horizons: server side on Calcite (for later)

Distant Horizons is client-only on the server for now (2026-12-20). This is the plan for adding its server side later.

Decisions (2026-12-20): serve LODs for the existing world, rebuild them on chunk save, no generation of unvisited
terrain. Later the same day, DH was moved to client-only for now.

**Feasibility:**

- **Client:** DH 3.4.1 supports 26.4, and players keep it as it is. Calcite would speak DH's server protocol: one plugin
  channel and about 10 messages, in play only.
- **Existing reimplementation:** the Paper plugin "DH Support" (gitlab.com/distant-horizons-team/distant-horizons-server-plugin,
  about 75 Java files, protocol 17 on `develop`) already does this.
- **Calcite's data:**
  - full-chunk saves pass an `Arc<Chunk>` through `crates/server/src/world/chunk_io.rs:224`
  - `IoHandle::scan` and `calcite_world::chunk::parse` read saved chunks

**Protocol facts:**

- **Channel:** `distant_horizons:msg`, according to DHS.
- **Framing:** a u16 protocol version, a u16 message id, an i32 tracker on trackable messages, then the body.
- **Messages:**
  1. CloseReason
  2. LevelInit
  3. RequestLevelInit
  4. SessionConfig
  5. Cancel
  6. Exception
  7. FullDataSourceRequest
  8. FullDataSourceResponse
  9. FullDataPartialUpdate
  10. FullDataSplit (16 KiB)
- **LOD unit:** a detail-6 section (64×64 columns, or 4×4 chunks).
  - Each column holds 64-bit points, top to bottom: id (32 bits), height (12), bottom Y (12), sky light (4), block
    light (4).
  - The id map holds strings `<biome>_DH-BSW_<block state>`.
  - DHS compresses with LZMA.
- **Unconfirmed:**
  - the helper encodings
  - the id-map string format
  - the `SessionConfig` codecs
  - the compression byte
  - whether DH 3.4.1 speaks protocol 17

**Steps:**

1. **Pin the protocol.** Shallow-clone the DH core (3.4.1 tag), DH Fabric and DHS. The GitLab API rate-limits.
   - Read `AbstractNetworkMessage` and `AbstractTrackableMessage`, `CommonPacketPayload`, the protocol constant, and
     `SessionConfig`.
   - Read `ClientNetworkState` and `ServerPlayerStateManager`, `FullDataSourceV2DTO`, `BlockBiomeWrapperPair.serialize`
     and `EDhApiDataCompressionMode`.
   - Write the result to `docs/dh-protocol.md`.
2. **Mod API additions:**
   - `ChunkSnapshot` (`Send + Sync`, backed by `Arc<Chunk>`)
   - `registrar.chunk_saved_stream()`, fed from the save path in `chunk_io.rs`
   - a `ChunkReader` handle that wraps `IoHandle::scan` and `parse`
   - `on_change_level`, hooked in `Game::teleport_player_across` (`crates/server/src/game/dimensions.rs:88`)
3. **`mods/distant_horizons`:**
   - `protocol.rs` and `session.rs`: SessionConfig takes the stricter value, generation is off, and LevelInit is sent
     per dimension.
   - `builder.rs`: 16 chunks make one section; runs of the same biome and block state are merged, as in DHS
     `FullBuilder`.
   - `store.rs`: plain files under `<world>/data/calcite_mods/distant_horizons/`.
   - Requests are served from the store or built on a worker thread, with rate limits, 16 KiB splits and a bandwidth
     limit.
   - Partial updates are sent on chunk save, within the real-time radius.
   - The mod reads the original `config/DistantHorizons.toml` and adds a `/dh stats` command.
   - It needs an LZMA crate.
4. **Record:** update `docs/PORTING.md` and the progress file.

**Verification:**

- message round trips
- builder unit tests
- a Java harness that decodes Calcite's bytes with DH 3.4.1's own classes, using `.vanilla/jdk-25`
- a scripted request, plus an update after `save-all`, in `tests/mods.rs`
- a real DH client on a copy of the world

**Risks:**

- the protocol changes about every 3 to 4 months
- block-state and biome strings must match exactly
- LOD building costs CPU and disk

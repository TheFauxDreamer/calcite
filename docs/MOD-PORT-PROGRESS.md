# Mod port: progress and resume notes

As of 2026-12-24. Branch `mod-api`; `origin` has it up to `6a5ec3d`, and everything after it is local commits.

The mod API is built and tested, and every server-side mod on the server's list is ported: Copper Rails, Friends & Foes
with Beekeeper Hut and Flowery Mooblooms, Clumps, Chunky, Xaero's two maps, Shulker Box Tooltip, No Chat Reports, Simple
Voice Chat and Distant Horizons. `.modpacks/serverside` loads them together, at the versions the server should run on
26.4.1 (13 jars, No Chat Reports 2.22.0 and Distant Horizons 3.5.0 included), and all 38 Fabric parity groups match
the Fabric server on it (2026-12-24). Next is switching the server to Calcite, on a copy of the world first.

**To resume:** follow [Resuming](#resuming).

## Where things are

| What | Where |
|---|---|
| Phase 1 plan (mod API) | `~/.claude/plans/so-rewriting-mods-in-structured-peach-of-6540ea7e-7047-4a19-ad18-7ddb28c9e357.md` |
| Copper Rails pilot plan (done) | `~/.claude/plans/how-doable-is-implementing-sequential-puffin-of-c58201cf-2077-470d-b076-f98044fbc3b9.md` |
| Modded content: how to build for a modpack, findings, pilot results | `docs/MODDED-CONTENT.md` |
| The pilot's modpack (Fabric API + Copper Rails), extracted | `.modpacks/pilot` (not in git) |
| Distant Horizons server port: plan and progress | `docs/DH-SERVER-PLAN.md` |
| Porting guide, Fabric to Calcite table, list of ported mods | `docs/PORTING.md` |
| The server's mods | `/Users/paul/Desktop/mods` |
| Mod API crate | `crates/mod-api` |
| Mods compiled into the build, in load order | `crates/mods/src/lib.rs` |
| Ported mods | `mods/<name>/` |
| Host inside the server | `crates/server/src/mods/`, `crates/server/src/game/mods/` |
| End-to-end test | `crates/server/tests/mods.rs` |
| Jar triage script | `tools/triage-mods.sh` |
| Modpack extraction | `tools/modpack-extract.sh` |
| Parity against the modpack's Fabric server | `crates/server/tests/network_parity/fabric.rs`, group `copper-rails` |

## Milestones

| # | Milestone | State |
|---|---|---|
| 1 | Build on this Mac (`tools/vanilla.sh` macOS fix) | Done, `efb97cc` |
| 2 | Skeleton: mod API, host, lifecycle, tick, join and leave; `mods/welcome` | Done, `d673115` |
| 3 | Commands, saved data, `permissions.toml`; `mods/homes` | Done, `d673115` |
| 4 | Cancellable breaks, placements and uses; `mods/claims` | Done, `d673115` |
| 5 | Chat events and mod channels | Done, `d673115` |
| 6 | Port your real mods | Done 2026-12-24: every server-side mod on the list |
| Phase 3 | Mods that add blocks, items, entities or dimensions | Copper Rails, then Friends & Foes with its add-ons (2026-12-23), checked against Fabric |

Checked on 2026-12-20: `cargo test --release -p calcite-server --features mods --test mods` passes (1 test, 3.4 s).

In the previous session, nine parity groups were run: chat, dig, dig-creative, place, block-uses, commands,
command-editing, client-requests and combat-respawn. Each matched vanilla twice: with the feature off, and with it on and
no mods loaded. The only difference is the macOS network thread name in `chat`, which comes from upstream.

## Mods list

The server's 20 jars, sorted with `tools/triage-mods.sh` and each jar's entrypoints on 2026-12-20, plus two mods that
are not in the folder.

| Mod | Version | Group | Status | Notes |
|---|---|---|---|---|
| [Copper Rails](https://modrinth.com/mod/copper-rails) | 1.1.0 | Adds content | Ported, `mods/copper_rails` | Needs a modpack build, nothing else. Matches the Fabric server packet for packet (`copper-rails` parity group) |
| [Friends & Foes](https://modrinth.com/mod/friends-and-foes) | 5.0.9 (server: 5.0.8) | Adds content | Ported, `docs/FRIENDS-AND-FOES-PLAN.md`: milestones 1 (build, own blocks), 2 (worldgen), 3 (passive mobs) and 4 (hostile mobs, with raids and patrols) done: all 12 entity types exist; milestones 5 (the Mixins on vanilla) and 6 (with all the server's other mods in `.modpacks/serverside`, all 28 Fabric groups together) are done | 12 entity types, 28 blocks, 50 items, 44 Mixins on vanilla. Ready for a copy of the real world (try it there before the live one) |
| Friends & Foes: Beekeeper Hut | 3.0.5 | Adds content (F&F add-on) | With F&F: generates as on Fabric, but for its moobloom | A structure, plus two structure processors written in Java |
| Friends & Foes: Flowery Mooblooms | 3.0.4 | Adds content (F&F add-on) | With F&F | Moobloom variant data and textures for F&F's moobloom |
| [Clumps](https://modrinth.com/mod/clumps) | 26.4.1.1 (server: 26.4.1, which pins 26.4) | Server logic | Ported, `mods/clumps` | Orbs clump whatever their value and are taken whole, Mending first. Matches the Fabric server; orb movement packets already differ from vanilla in Calcite itself |
| [Chunky](https://modrinth.com/mod/chunky) | 1.5.123 (server: 1.5.120) | Server logic | Ported, `mods/chunky` | Pre-generation and trimming, every command, the progress boss bar, saved tasks that continue after a restart, and `debug map`. Matches the Fabric server, generated chunks included. ChunkyBorder's `border` commands belong to a separate mod |
| [Xaero's Minimap](https://modrinth.com/mod/xaeros-minimap) | 26.6.4 | Client, with a server half | Server half ported, `mods/xaero` (with XaeroLib) | Config channels and server profiles that operators edit from the client, the rules (cave mode, radar), the world's map id, and players tracked on each other's maps when `everyone_tracks_everyone` is on. Matches the Fabric server packet for packet. Profile creation is limited to editors with plain-file-name ids, where the original lets any client create one anywhere |
| [Xaero's World Map](https://modrinth.com/mod/xaeros-world-map) | 1.47.5 | Client, with a server half | Server half ported, `mods/xaero` | As Minimap, without the radar rule; it leaves tracking to the minimap for clients that have both |
| [Shulker Box Tooltip](https://modrinth.com/mod/shulkerboxtooltip) | 5.4.4 | Client, with a server half | Server half ported, `mods/shulker_box_tooltip` | The handshake, ender chest previews (ACTIVE, PASSIVE, NONE) and the original config file. Matches the Fabric server packet for packet |
| Passive Shield | 4.1 | Server logic | Ported, `mods/passive_shield` | Needs nothing on the client. Matches the Fabric server packet for packet (2026-12-26) |
| Players Time Limit | 1.0.2 (Minecraft 1.20.1) | Server logic | Written anew, `mods/players_time_limit`, on branch `players-time-limit` | Needs nothing on the client. Daily limits per weekday, asked for on 2026-12-29. No version for 26.4.1 to compare with: unit tests and `tests/mods/time_limit.rs` |
| Simple Backpacks | 5.2.1 (for 26.3; private 26.4.1 build) | Adds content | Ported, `modded/backpacks` | Clients need the mod. Simpler recipes than the original, without the iron frames. Matches the Fabric server packet for packet (2026-12-26) |
| [Immersive Aircraft](https://modrinth.com/mod/immersive-aircraft) | 1.7.0 (for 26.2; private 26.4.1 build) | Adds content | Ported, `modded/aircraft` | Clients need the mod. Matches the Fabric server packet for packet (2026-12-27). With the Aether, also flies up into it, which is not in either mod (`docs/PORTING.md`) |
| The Aether | 1.5.11 (for 1.21.1; private 26.4.1 build) | Adds content | Ported, `modded/aether`, `docs/AETHER-PLAN.md` | Clients need the mod. The dimension, its dungeons and bosses, mobs, mounts, gear and accessories match the Fabric server packet for packet (2026-12-27) |
| [Sit](https://modrinth.com/mod/sit) | 1.5.3 | Adds content | Ported, `modded/sit` | Clients need the mod. A seat left by teleport or death goes, which the mod keeps until a restart; the rest matches the Fabric server packet for packet (2026-12-28) |
| Better End, with BCLib, World Weaver and WunderLib | 26.401.4 | Adds content | Ported, `modded/betterend` | Clients need all four mods. The Nether stays vanilla, and the libraries' `/wover` and `/bclib` are left out; the other differences are in `BETTER-END-PLAN.md` (2026-12-29) |
| [Simple Voice Chat](https://modrinth.com/plugin/simple-voice-chat) | 2.6.28+26.4.1 (server: 2.6.28+26.4, which pins 26.4) | Server logic | Ported, `mods/voice_chat` | The voice server on UDP with per-player encryption, proximity, whispers, spectators, groups, pings, time-outs, `/voicechat`, permissions, `force_voice_chat` and the rate limit, from the original config files. Matches the Fabric server (`voicechat` and `voicechat-config` parity groups), the client's UDP side included. Needs Fabric API 0.170.1 on clients and in the modpack. The plugin API is not ported |
| [No Chat Reports](https://github.com/Aizistral-Studios/No-Chat-Reports) | 2.22.0 | Server logic | Ported, `mods/no_chat_reports` | Not in the folder, but on the server. Everything its server half does, `demandOnClient` included (since 2.22.0 a chat session update is ignored, and with it on, its sender disconnected: vanilla clients send one, NCR clients do not). Reads the original `config/NoChatReports/NCR-Common.json` and writes it back with the readme. Matches the Fabric server (`no-chat-reports`, `-demand`, `-off` groups, `.modpacks/ncr`) |
| [Distant Horizons](https://modrinth.com/mod/distanthorizons) | 3.5.0 for 26.4.1 | Server logic | Ported, `mods/distant_horizons`: all six milestones (handshake, session config, level keys; LODs built from loaded and saved chunks and from chunks on disk, stored in DH's own SQLite file, served with splits, rate limits and sync on load; real-time updates with beacon beams; the config file as DH writes it and the `/dh` commands; its Chunky support; checked with all the other mods in `.modpacks/serverside`) | Plan and progress in `docs/DH-SERVER-PLAN.md`. LGPL-3, so adapting it is allowed. Runs every generator mode as `PRE_EXISTING_ONLY`: generating terrain nobody visited stays out, as decided on 2026-12-20. Clients need DH 3.5.0 for 26.4.1 |
| C2ME, Lithium, FerriteCore, Krypton, ScalableLux | | Performance | Not needed | Calcite replaces them |
| Fabric API, Cloth Config, YACL | | Libraries | Not needed | |
| spark | 1.10.201 | JVM profiler | Not needed | Profiles the JVM; Calcite has `/perf` and `/jfr` |
| Disable Player Reporting | 1.2 | Client-only | Ignore | No Chat Reports covers it |
| LambDynamicLights | | Client-only | Not needed | Players keep it on their own client |

Each mod goes into one of four groups:

- **Client-only:** nothing to do. Players keep the mod and it works on Calcite.
- **Data-only:** recipes, loot tables or worldgen shipped as a mod. It becomes a datapack.
- **Server logic:** commands, protection, chat, economy, teleports. It ports onto the mod API, sometimes with a new event.
- **Adds content:** blocks, items, entities or dimensions. It needs Phase 3.

`~/Library/Application Support/minecraft/mods` on this Mac is an old 1.20.1 client setup, not the server's mods. Do not
use it.

## 26.4.1 versions (checked 2026-12-23)

Each jar in `/Users/paul/Desktop/mods` looked up on Modrinth by its SHA-1, with the newest Fabric release for 26.4.1,
and the Minecraft range its `fabric.mod.json` declares (Fabric Loader refuses a mod whose range leaves 26.4.1 out).

| Mod | On the server | Newest for 26.4.1 | Loads on 26.4.1 as is | For the port |
|---|---|---|---|---|
| Friends & Foes | 5.0.8 (`>=26.4`) | 5.0.9 (2026-12-19) | Yes, but see the next column | 5.0.9's one change: the citadel's `extraSpawningChecks` asks `NoiseColumn.isSolid` instead of `getBlock(y).isAir()`. In 26.4.1 a base column holds solid ground as `null`, so 5.0.8 throws on any citadel candidate whose samples meet solid ground (the Nether crash 5.0.9 fixes). Calcite's port already treats solid as not clear, as 5.0.9 does. Update the server to 5.0.9 |
| Beekeeper Hut | 3.0.5 (`>=26.4`) | 3.0.5 | Yes | Nothing |
| Flowery Mooblooms | 3.0.4 (`>=26.4`) | 3.0.4 | Yes | Nothing |
| Copper Rails | 1.1.0 (`~26.4`) | Not on Modrinth | Yes | Nothing found |
| Clumps | 26.4.1 (pinned to `26.4`) | 26.4.1.1 (2026-12-19) | **No** | The modpacks already run 26.4.1.1 (`.modpacks/jars`); the server needs it too. Only a port |
| Chunky | 1.5.120 (`>=26.4`) | 1.5.123 (2026-12-18) | Yes | 1.5.123 changes only how `FabricWorld` waits for a chunk's full-status future on the main thread; nothing the port does differently |
| Xaero's Minimap, World Map | 26.6.4, 1.47.5 (`<26.5`) | Same | Yes | Nothing |
| Shulker Box Tooltip | 5.4.4 (`>=26.3`) | 5.4.4 | Yes | Nothing |
| No Chat Reports | (not in the folder) | v2.22.0 (26.4, 26.4.1) | Yes | Ported against 2.22.0 (`.modpacks/jars`), checked against a Fabric server running it |
| Simple Voice Chat | 2.6.28+26.4 (pinned to `26.4`) | 2.6.28+26.4.1 (2026-12-17) | **No** | Same version, built for 26.4.1, which breaks Fabric API below 0.169.5. Ported against it (`mods/voice_chat`) |
| Distant Horizons | 3.4.1-26.4 (removed from the folder when it went client-only) | 3.5.0-26.4.1 (2026-12-24) | **No**: 3.4.1 is for 26.4 | Ported against 3.5.0 (network protocol 17). Clients on 26.4.1 install 3.5.0 themselves; Calcite needs no jar. `.modpacks/serverside` has it since 2026-12-24 (the pack without it is kept as `.modpacks/serverside-nodh`) |
| Fabric API | 0.169.4+26.4.1 | 0.170.1+26.4.1 (2026-12-22) | Yes | Needed: Simple Voice Chat 2.6.28+26.4.1 breaks anything below 0.169.5. From 0.169.5 registry sync also syncs `minecraft:game_rule` and counts `brigadier:` entries as modded; neither changes the handshake for these mods, which add no game rules or argument types. 0.170.1's Convention Tags apply tag alias groups, which Calcite now does too. `.modpacks/serverside` runs 0.170.1 since 2026-12-24 (0.169.4's is kept as `.modpacks/serverside-0169`) |
| Cloth Config, YACL, spark | 26.4.173, 3.9.12, 1.10.201 | Same | Yes | Not needed |
| Lithium, C2ME, ScalableLux, Krypton, FerriteCore | 0.27.0, 0.4.2-alpha.0.159, 0.3.0-alpha.0.10, 0.3.3, 9.0.0 | 0.27.1, 0.4.2-alpha.0.175, 0.3.0-alpha.0.11, 0.3.3, 9.0.0 | **No** for Lithium 0.27.0, whose `LevelChunkMixin` finds no target in 26.4.1's `LevelChunk` and stops the game; its range alone allows 26.4.1 | Not needed on Calcite; clients that keep them need the 26.4.1 builds |
| Disable Player Reporting | 1.2 (`~26.4`, client) | Not on Modrinth | Yes | Ignored |

### The mods folder for clients (2026-12-24)

`/Users/paul/Desktop/mods` now holds versions that load on 26.4.1: Clumps 26.4.1.1, Simple Voice Chat 2.6.28+26.4.1,
Fabric API 0.170.1, Friends & Foes 5.0.9, Chunky 1.5.123, Lithium 0.27.1, C2ME 0.4.2-alpha.0.175 and ScalableLux
0.3.0-alpha.0.11, the first five byte-for-byte those `.modpacks/serverside` was checked with. The jars they replaced are
in `/Users/paul/Desktop/mods-replaced-26.4`. A Fabric 26.4.1 server with the whole folder starts and stops cleanly
(Fabric Loader 0.20.1, which Clumps, C2ME and Voice Chat need). What only a client loads, such as Disable Player
Reporting and the client halves of Xaero's maps, Shulker Box Tooltip, YACL and Cloth Config, still wants a try with a
real 26.4.1 client; Xaero's builds are marked for 26.4.1 by their authors, the others are the newest there are.

## Work order

1. ~~Copper Rails pilot: modded blocks, Fabric registry sync, and "behaves like" lookups.~~ Done 2026-12-20.
2. ~~Friends & Foes plan, built on what the pilot taught, then Beekeeper Hut and Flowery Mooblooms.~~ Done 2026-12-23:
   all six milestones, checked together with the other mods (`.modpacks/serverside`).
   Since 2026-12-24 `.modpacks/serverside` holds every server mod at the version the server should run on 26.4.1
   (Fabric API 0.170.1, Friends & Foes 5.0.9, Chunky 1.5.123, Clumps 26.4.1.1, Simple Voice Chat 2.6.28+26.4.1), and all
   30 Fabric groups pass on it together.
3. ~~Small ports: Clumps, Chunky, Xaero's server half, Shulker Box Tooltip's server half.~~ Done 2026-12-21.
4. Switch the server to Calcite.
5. ~~Simple Voice Chat.~~ Done 2026-12-24, before the switch.
6. ~~Distant Horizons server half.~~ Done 2026-12-24: all six milestones in `docs/DH-SERVER-PLAN.md`, and with it in
   `.modpacks/serverside` all 35 Fabric groups pass together.
7. ~~Gaps found on 2026-12-24~~, when asked whether every port was complete: Friends & Foes' DataFixer mixins and its
   structure mobs (`docs/FRIENDS-AND-FOES-PLAN.md`, "Gaps found afterwards"), and the rest of No Chat Reports'
   server half, now checked against Fabric too. `.modpacks/serverside` holds No Chat Reports since then (the pack
   without it is `.modpacks/serverside-noncr`), and all 38 Fabric groups pass on it together.

## What the API covers

- **Events:**
  - server started and stopping, tick start and end, join and disconnect
  - block break before and after, attack block, use block, use item, use entity, attack entity
  - chat: allow, after, and how outgoing chat is delivered
  - custom payloads in play
  - a player's level info, placement after joining, tick, and op changes
  - a chunk the mod asked for reaching full status; any chunk loading or saving, with a frozen copy of it
  - other mods' signals (`ChunkyAPI.onGenerationProgress`), and whether a mod is loaded
- **Modded content:** a modded block standing in for a vanilla one (`block_behaves_like`), and hooks inside the game's
  tick: minecart top speed and powered-rail push.
- **Commands:** Brigadier-style trees, vanilla argument types, op levels and permission nodes, and suggestions the
  server works out.
- **Storage:** saved data per mod, config files, a scheduler, fields in the server list ping.
- **Server facade:**
  - players
  - messages, action bar, titles, broadcast
  - get and set a block
  - teleport, give, kick
  - op level, permissions
  - run a command, send a payload
  - load a chunk with a ticket, the world and level folders, the world border, spawn, data version
  - boss bars

Not covered yet. Add each one when a ported mod needs it:

- entity events: damage, death
- loot table changes
- data attached to players and entities
- reading or changing inventories (only `give` exists)
- spawning or changing entities
- a chest-menu GUI helper, the equivalent of `sgui`
- custom payloads during the configuration phase for mods (the server's own Fabric registry sync uses them), which NCR's
  `demandOnClient` needs
- behaviour of modded blocks beyond their vanilla class, block entities, and modded entities (Friends & Foes)

## Assessment of the plan

The approach holds up for server-logic mods:

- The API copies Fabric API's event names and meanings. Homes, claims and No Chat Reports each ported close to line by
  line.
- Changes to Calcite's own files are one-line hooks: 108 lines across 22 files. Without `--features mods`, the server is
  upstream Calcite.
- Each port is tested twice: unit tests through `FakeServer`, and a scripted end-to-end run on the real server.

Risks, most serious first:

1. **Mods that add content.** Friends & Foes and Copper Rails are kept, so Phase 3 is the critical path. The pilot built
   the extraction on Fabric and Fabric's registry sync, and block states stay well under the cap of about 65,000. Still
   to come: modded entities with their AI, custom registries, and block behaviour beyond the vanilla class. A build
   without the modpack loads modded blocks as air and drops modded mobs, so only ever point Calcite at a copy of the
   world.
2. **Server mods built on Mixin.** Each Mixin needs an event that does the same job. Some will need new hooks in
   Calcite's files, and each hook adds to the cost of every rebase.
3. **Upstream drift.** `mod-api` merged `upstream/main` up to dde29d9 on 2026-12-23: Minecraft 26.4.1 (protocol 779),
   beta 5.2 and the exploring-player performance work. Two files conflicted and one upstream API change (`Growing`'s
   level became a `RefCell`) needed a fix. Clients must now be 26.4.1, and the live server's Clumps and Simple Voice
   Chat jars are 26.4-only builds with 26.4.1 replacements on Modrinth (Clumps 26.4.1.1, Voice Chat 2.6.28+26.4.1).
4. **No real client yet.** The build has been tested only with scripted players. On a copy of the world, check these
   with a 26.4.1 client:
   - tab completion of mod commands
   - refused breaks and uses putting the client back in step
   - No Chat Reports
5. **No CI on the fork.** The plan's "CI on every rebase" is not set up, and `.github` has no workflows.

## Open decisions

1. **How far a porting tool should go.** Still open. A fully automatic jar-to-Calcite converter is not possible for
   mods with code, because their compiled Java and Mixin patches target vanilla classes that Calcite doesn't have.
   Data-only mods convert completely. 26.4 ships with Mojang's readable names, so mapping calls automatically is
   practical. The options:
   - **Assistant and skeleton (recommended):** turns data into a datapack. It writes a report that maps each Fabric
     event, vanilla call and Mixin to Calcite or marks it as a gap. It also generates a mod crate with events and
     commands wired up. The logic is then ported by hand from the decompiled source.
   - **Report only:** sorts the mods and lists what each needs, with no generated code.
   - **Also translate method bodies:** everything above, plus Java-to-Rust translation of simple methods. It is much
     more work, and the results are uneven.
2. **Which jars to test the tool on.** Answered by the list: the 20 jars in `/Users/paul/Desktop/mods`.
3. **Whether the bigger mods add content.** Answered: yes, and all four content mods are kept (2026-12-20).

## Resuming

1. **Switch the server to Calcite**, on a copy of the world first:
   - build with `CALCITE_MODPACK=.modpacks/serverside` and `--features mods` (`docs/MODDED-CONTENT.md`)
   - copy the Fabric server's `config/` files the ports read (Copper Rails, Shulker Box Tooltip, Chunky, Xaero's maps,
     Voice Chat, Distant Horizons, No Chat Reports)
   - homes is on and each `/home` costs 5 experience levels (`config/homes.toml`, written at first start; set
     `home_cost_levels` there, or grant `homes.free` in `permissions.toml`); the example mods `welcome` and `claims`
     stay off unless `config/calcite-mods.toml` lists them under `enabled`
   - join with a real 26.4.1 client with the client mods in `/Users/paul/Desktop/mods` plus Distant Horizons 3.5.0, and
     go through the checks under "No real client yet"
2. **Bring `mod-api` up to date with upstream** before each test on the real world, then run the end-to-end test and
   all Fabric groups on `.modpacks/serverside`:

   ```sh
   git fetch upstream
   git switch main && git merge --ff-only upstream/main
   git switch mod-api && git merge main
   ```

3. **For each new port:**
   - create `mods/<name>` and add it to `crates/mods`, with its original's entrypoint
   - write unit tests with `FakeServer`
   - add parity groups against the modpack's Fabric server
   - add a row to "Ported so far" in `docs/PORTING.md`
   - update the mods table in this file

To sort a new jar: `tools/triage-mods.sh <folder> | column -t -s "$(printf '\t')"`.

- `env=client`: client-only.
- `classes=0` and `data>0`: data-only.
- `blocks`, `items` or `entities` above 0: adds content.
- `env=*`: check the entrypoints. A `server` entrypoint or a `main` one usually means server logic.

To restart with Claude Code: "Read `docs/MOD-PORT-PROGRESS.md`, then help me switch the server to Calcite on a copy of
the world."

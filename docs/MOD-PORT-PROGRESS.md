# Mod port: progress and resume notes

As of 2026-12-20. Branch `mod-api` at `19116a3`, pushed to `origin`.

The mod API (Phase 1, milestones 1 to 5) is built, tested and pushed. Milestone 6, porting your real mods, is waiting on
the mods folder from your 26.4 Fabric server. One mod is ported (No Chat Reports, server side), one is ruled out
(LambDynamicLights, client-only), and nothing else has been sorted yet.

**To resume:** copy the server's `mods` and `config` folders to this Mac, then follow [Resuming](#resuming).

## Where things are

| What | Where |
|---|---|
| The plan | `~/.claude/plans/so-rewriting-mods-in-structured-peach-of-6540ea7e-7047-4a19-ad18-7ddb28c9e357.md` |
| Porting guide, Fabric to Calcite table, list of ported mods | `docs/PORTING.md` |
| Mod API crate | `crates/mod-api` |
| Mods compiled into the build, in load order | `crates/mods/src/lib.rs` |
| Ported mods | `mods/<name>/` |
| Host inside the server | `crates/server/src/mods/`, `crates/server/src/game/mods/` |
| End-to-end test | `crates/server/tests/mods.rs` |
| Jar triage script | `tools/triage-mods.sh` |

## Milestones

| # | Milestone | State |
|---|---|---|
| 1 | Build on this Mac (`tools/vanilla.sh` macOS fix) | Done, `efb97cc` |
| 2 | Skeleton: mod API, host, lifecycle, tick, join and leave; `mods/welcome` | Done, `d673115` |
| 3 | Commands, saved data, `permissions.toml`; `mods/homes` | Done, `d673115` |
| 4 | Cancellable breaks, placements and uses; `mods/claims` | Done, `d673115` |
| 5 | Chat events and mod channels | Done, `d673115` |
| 6 | Port your real mods | Started: No Chat Reports done; the rest waits on the mod list |
| Phase 3 | Mods that add blocks, items, entities or dimensions | No plan yet |

Checked on 2026-12-20: `cargo test --release -p calcite-server --features mods --test mods` passes (1 test, 3.4 s).

In the previous session, nine parity groups were run: chat, dig, dig-creative, place, block-uses, commands,
command-editing, client-requests and combat-respawn. Each matched vanilla twice: with the feature off, and with it on and
no mods loaded. The only difference is the macOS network thread name in `chat`, which comes from upstream.

## Mods list

| Mod | Side | Group | Status | Notes |
|---|---|---|---|---|
| [No Chat Reports](https://github.com/Aizistral-Studios/No-Chat-Reports) | both | Server logic | Ported, `mods/no_chat_reports` | Reads the original `config/NoChatReports/NCR-Common.json`. `demandOnClient` is not supported: it needs payloads during the configuration phase |
| [Distant Horizons](https://modrinth.com/mod/distanthorizons) 3.4.1 | both | Server logic + world data | Planned, to build after the list is sorted | The server side sends LODs beyond view distance and updates distant changes. The plan covers serving LODs for the existing world, rebuilt on chunk save, with no generation of unvisited terrain. Plan: `~/.claude/plans/how-doable-is-implementing-sequential-puffin-of-c58201cf-2077-470d-b076-f98044fbc3b9.md` |
| LambDynamicLights | client | Client-only | Not needed | Players keep it on their own client |
| *The rest of the 26.4 server list* | | | Not sorted | |

Each mod goes into one of four groups:

- **Client-only:** nothing to do. Players keep the mod and it works on Calcite.
- **Data-only:** recipes, loot tables or worldgen shipped as a mod. It becomes a datapack.
- **Server logic:** commands, protection, chat, economy, teleports. It ports onto the mod API, sometimes with a new event.
- **Adds content:** blocks, items, entities or dimensions. It needs Phase 3.

Libraries (Fabric API, Cloth Config, Architectury, YACL and similar) need no port. Drop them unless a ported mod needs
their config files.

`~/Library/Application Support/minecraft/mods` on this Mac is an old 1.20.1 client setup, not the server's mods. Do not
use it for the real list.

## What the API covers

- **Events:**
  - server started and stopping, tick start and end, join and disconnect
  - block break before and after, attack block, use block, use item, use entity, attack entity
  - chat: allow, after, and how outgoing chat is delivered
  - custom payloads in play
- **Commands:** Brigadier-style trees, vanilla argument types, op levels and permission nodes.
- **Storage:** saved data per mod, config files, a scheduler, fields in the server list ping.
- **Server facade:**
  - players
  - messages, action bar, titles, broadcast
  - get and set a block
  - teleport, give, kick
  - op level, permissions
  - run a command, send a payload

Not covered yet. Add each one when a ported mod needs it:

- entity events: damage, death
- loot table changes
- data attached to players and entities
- reading or changing inventories (only `give` exists)
- spawning or changing entities
- a chest-menu GUI helper, the equivalent of `sgui`
- custom payloads during the configuration phase, which client-mod handshakes such as NCR's `demandOnClient` use
- registering blocks, items or entities (Phase 3)

## Assessment of the plan

The approach holds up for server-logic mods:

- The API copies Fabric API's event names and meanings. Homes, claims and No Chat Reports each ported close to line by
  line.
- Changes to Calcite's own files are one-line hooks: 108 lines across 22 files. Without `--features mods`, the server is
  upstream Calcite.
- Each port is tested twice: unit tests through `FakeServer`, and a scripted end-to-end run on the real server.

Risks, most serious first:

1. **Mods that add content.** If any mod you can't do without adds blocks, items, entities or dimensions, Phase 3 is the
   critical path and it has no plan yet. Phase 3 is much bigger than Phase 1:
   - extract the modded registries on Fabric
   - send the same registry sync that Fabric sends
   - rewrite each block's and entity's behaviour in Rust
   - stay under the cap of about 65,000 block states

   Until it exists, modded blocks load as air. Only ever point Calcite at a copy of the world.
2. **Server mods built on Mixin.** Each Mixin needs an event that does the same job. Some will need new hooks in
   Calcite's files, and each hook adds to the cost of every rebase.
3. **Upstream drift.** `upstream/main` is 4 commits (25 files) ahead of `main`, as of the last fetch on 2026-12-20. Two
   of those files are also changed on `mod-api`: `crates/protocol/src/custom_payload.rs` and
   `crates/server/src/game/client_debug.rs`. Expect small conflicts on the first rebase. The weekly rebase has not been
   run yet.
4. **No real client yet.** The build has been tested only with scripted players. On a copy of the world, check these
   with a 26.4 client:
   - tab completion of mod commands
   - refused breaks and uses putting the client back in step
   - No Chat Reports
5. **No CI on the fork.** The plan's "CI on every rebase" is not set up, and `.github` has no workflows.

## Open decisions

The previous session asked three questions about milestone 6, and they are still unanswered:

1. **How far a porting tool should go.** A fully automatic jar-to-Calcite converter is not possible for mods with code,
   because their compiled Java and Mixin patches target vanilla classes that Calcite doesn't have. Data-only mods convert
   completely. 26.4 ships with Mojang's readable names, so mapping calls automatically is practical. The options:
   - **Assistant and skeleton (recommended):** turns data into a datapack. It writes a report that maps each Fabric
     event, vanilla call and Mixin to Calcite or marks it as a gap. It also generates a mod crate with events and
     commands wired up. The logic is then ported by hand from the decompiled source.
   - **Report only:** sorts the mods and lists what each needs, with no generated code.
   - **Also translate method bodies:** everything above, plus Java-to-Rust translation of simple methods. It is much
     more work, and the results are uneven.
2. **Which jars to test the tool on:** your 26.4 server mods (preferred), 26.4 samples from Modrinth, or the 1.20.1
   jars on this Mac. The 1.20.1 jars can test only sorting and datapack conversion.
3. **Whether the bigger mods add content.** The triage step below answers this.

## Resuming

1. **Copy the server's mods** to a folder outside the repo, for example `~/calcite-mods-input/mods/`. Also copy its
   `config/`, because ports read the original config files.
2. **Sort them:**

   ```sh
   tools/triage-mods.sh ~/calcite-mods-input/mods | column -t -s "$(printf '\t')"
   ```

   It prints one line per jar: id, version, `env`, Mixin configs, classes, data files, and the number of blocks, items
   and entities named in the mod's English lang file. Read each line like this:
   - `env=client`: client-only.
   - `classes=0` and `data>0`: data-only, so it becomes a datapack.
   - `blocks`, `items` or `entities` above 0: adds content, so it needs Phase 3.
   - `env=*` with none of the above: server logic, or a client mod that doesn't declare its side. Check the mod page and
     its Mixins.

   The script doesn't look inside nested jars (`META-INF/jars/`). That's how Fabric API shows `classes=0`. Fill in the
   mods table above with the results.
3. **Decide on Phase 3.** If a mod you can't do without adds content, plan Phase 3 before porting anything else.
4. **Answer the open decisions** above.
5. **Rebase before the first port.** Bring `mod-api` up to date with upstream, then run the end-to-end test and the
   nine parity groups:

   ```sh
   git fetch upstream
   git switch main && git merge --ff-only upstream/main
   git switch mod-api && git rebase main
   ```

6. **Port the server-logic mods, smallest first.** For each mod:
   - create `mods/<name>` and add it to `crates/mods`
   - write unit tests with `FakeServer`
   - extend `crates/server/tests/mods.rs`
   - add a row to "Ported so far" in `docs/PORTING.md`
   - update the mods table in this file

To restart with Claude Code: "Read `docs/MOD-PORT-PROGRESS.md` and the plan. The server's mods are in `<path>`. Sort them
and fill in the mods table."

# Keep an aircraft's engine running between the Overworld and the Aether

## Context

Paul reports that when he flies between the Aether and the Overworld, the plane's engine goes to 0 and stays there until
he throttles up again. He asked for research first, on a separate branch.

**Verdict: feasible, and small.** Paul's choices (2026-12-29): cover flying up and falling down only (portals stay as in
the original mod), and fix the client part by updating the private Immersive Aircraft jar.

## What the research found

An aircraft has two engine values, and a crossing always makes a new aircraft entity, so both can be lost.

| Value | Where it lives | Now |
| --- | --- | --- |
| Throttle (`ENGINE`, what the pilot sets) | server, synced to clients, never saved | Kept since a6d03b8 (`aircraft::underway` / `resume`) |
| Power (`enginePower`, follows the throttle) | each client computes its own | Restarts from 0 on every crossing |

**"Stays at 0" is a lost throttle.** Most likely Paul played a server from before the fix:

- The only play session in `aether-play` is 2026-12-27 21:24. `mod-api` at that evening's Aether merge (e981597) did not
  have a6d03b8, and without it both falling out and portals turn the throttle off.
- That folder's server was replaced on 2026-12-28 and not started since: it never wrote `config/aether-climb.toml`.
- All three servers in `calcite-final` contain the fix, but there is no sign they were run in place. Paul may have run one
  elsewhere, so this is likely, not proven.

**There is a gap in our testing.** Every earlier real-client plane run held the throttle key through the crossing, which
would hide a lost throttle. Airships and warships turn their own engine back on. A plane with the key released was only
tested with a scripted player.

**The power restart is confirmed.** On a real client the throttle read 1.0 straight after crossing, and power read:

| Aircraft | Just after | 1 second later | Sinks about |
| --- | --- | --- | --- |
| Biplane | 0.05 | 0.66 | 5 blocks |
| Airship | 0.04 | 0.36 | 20 blocks |
| Warship | 0.05 | 0.22 | 41 blocks |

**A small race on the server.** The new aircraft is announced with throttle 0 and corrected later in the same tick
(`resume` runs after `spawn_entity`). A client that ticks in between can send its own low throttle back and overwrite ours.

## Approach

1. **Branch.** `aircraft-engine` from `mod-api`, in its own worktree `~/Documents/GitHub/calcite-aircraft-engine`. Commit
   these findings as `docs/AIRCRAFT-ENGINE-PLAN.md`.
2. **Reproduce first.** Current build, real client, biplane, throttle key released before crossing, up and down. Also a
   gyrodyne. If the throttle holds, the old build was the cause. If it drops, find what sends the 0 before going on.
3. **Server: announce the right throttle from the start.** Set throttle, power and fuel use on the new aircraft before it
   is spawned, and restore seats afterwards as now. Only for flying up and falling down, so portals do not change.
   - `crates/server/src/game/entities/aircraft/crossing.rs`: split `resume` into engine (before) and seats (after)
   - `crates/server/src/game/entities/crossing.rs`: `move_departed_across` applies the engine part before `spawn_entity`
   - `crates/server/src/game/aether_climb.rs`: `fly_across` passes it along
4. **Client jar: no restart from 0.** In `~/Documents/GitHub/immersive-aircraft-26.4.1`, `EngineVehicle.tick`: on an
   aircraft's first client tick, if the throttle is above 0, call the existing `enginePower.reset(getEngineTarget())`.
   The mod never saves the throttle, so a parked or reloaded aircraft still starts at 0.
   - Update `docs/patches/immersive-aircraft-1.7.0-for-26.4.1.patch` with the change.
5. **Docs.** Correct "Flying up into the Aether" in `docs/PORTING.md`. Leave the arrival height alone, because players
   with the old jar still sink.

The new jar changes no packets or registries, so old jars can still join and behave as today.

## Verification

- `crates/server/tests/mods/climb.rs`: the aircraft's first data packet already has the throttle, and no later packet
  turns it off, in both directions and with two riders.
- Real client, new jar: biplane, gyrodyne, airship and warship, up and down, key released. Throttle unchanged, power at
  its old level on the first tick, almost no sinking. Then once with the old jar to confirm it still joins.
- The `aircraft-*` and `aether-*` Fabric comparison groups still pass, run one process at a time.

## After it works

Ask Paul before merging into `mod-api` or replacing anything in `calcite-final`. Friends then need the new
`immersive_aircraft` jar to get the instant engine.

## Results (2026-12-29)

- **Reproduced on `mod-api` 921ae4c with a real client:** a biplane at 0.6 throttle, key released, kept 0.6 both ways. Only
  its power restarted from 0. So an engine that stays off comes from a server without a6d03b8.
- **After the change, with the new jar:** biplane, gyrodyne, airship and warship kept their throttle both ways and had full
  power from the first tick they flew. The warship sank 0.4 blocks over the next 30 ticks, the airship the same.
- **Old jar on the new server:** joins, keeps its throttle, and restarts its power from 0 as before.
- A gyrodyne below 100% winds down by itself while nobody pedals. That is the mod's own behaviour, crossing or not.
- **The race described above cannot hit the pilot:** a player who has just arrived is told of the aircraft only after its
  throttle is set. The server change gives two other things: the first data has the fuel too (it read 0 for a tick or two),
  and players who are in the Aether already are told of an aircraft with its engine on.
- **Together with Better End** (`mod-api` 31243cc8, the pack `serverside-better-end`): real clients with the whole friends' pack kept
  the engine on in a biplane, a gyrodyne and a warship, both ways. The unit tests passed with and without mods, and so did the
  five tests in `tests/mods.rs`.
- **Compared with Fabric:** 39 related vanilla groups matched, and 117 of the 120 mod groups, every aircraft group among them. The
  other three do not come from this change. `aether-aerbunny` (one ore block in the End) matched in both reruns.
  `friendsandfoes-structures` (the order of a book's two enchantments) and `betterend-gear` (a pushed mob's drift) differ in the same
  way without this change, and Fabric differs from itself there from run to run.

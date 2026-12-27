# Sit on Calcite: plan

**Status (2026-12-27): saved for later at Paul's request. Not started: no branch, downloads or code exist yet.**

When picking this up:

1. Check for newer builds of Sit and Forge Config API Port, and that the server is still on Minecraft 26.4.1.
2. Check whether `aether` has reached `mod-api`. If so, the settings sync code is already there and needn't be brought over.
3. Add the row to `docs/MOD-PORT-PROGRESS.md` when the port is done, as for the other small mods.

## Context

Paul asked about `~/Downloads/sit-fabric-26.4.1-1.5.3.jar`: right-click a bottom slab or upright stairs with an empty main
hand to sit on it. It is MIT licensed and made for 26.4.1. The jar holds ten small classes and one mixin. Expected
effort: one to two hours, between Passive Shield (under an hour) and Simple Backpacks (about an hour and a half) on
2026-12-26.

## What the server half does

- **Sitting:** needs the top face clicked, an empty main hand, no sneaking, air above, nobody already seated there, and the
  player within `block_reach_distance` (default 4; 0 means standing on the block). Then it spawns an invisible
  `sit:entity_sit` at the block's centre and seats the player.
- **Standing up:** returns the player to where they were before sitting, one block higher if there is no solid floor there.
  The seat is removed.
- **Breaking the block** ejects the player.
- **Its mixin** hides one build-height message when a block at the height limit is clicked.
- **Its setting** is synced to clients through Forge Config API Port.

## Approach

- On `mod-api`, in a worktree of its own: a small 1:1 port. `aether` gets it by the usual merge.
- Seat entity and rules in `crates/server/src/modded/sit/`, with the entity beside the other modded ones in
  `crates/server/src/game/entities/`. Reuse the riding and `dismount.rs` code, and Immersive Aircraft as the pattern for a
  modded vehicle.
- Settings sync: bring over the Forge Config API Port parts of `crates/server/src/modded/aether/config.rs` and
  `network_parity/join.rs`, which only `aether` has, as shared code so the later merge stays simple.
- The build-height message: a hook at the matching `send_build_limit` call in `crates/server/src/game/play/placing.rs`.
- Modpack `.modpacks/sit` (Fabric API 0.170.1, Sit, Forge Config API Port 26.4.4), own `CARGO_TARGET_DIR`.
- Row in `docs/MOD-PORT-PROGRESS.md`, one commit. Not pushed.
- Friends' packs: Sit goes in `required` (it adds an entity type), with Forge Config API Port. The Aether's jar already
  bundles that library, but the pack without the Aether needs it separately.

## Verification

- Parity group `sit`: slabs and stairs in both halves, held item, sneaking, blocked above, occupied, out of range, standing
  up with and without a floor, breaking the block, two players, logging out while seated, a server restart while seated.
- Unit tests, the existing Fabric groups with Sit in the combined pack, and a real client sitting down.

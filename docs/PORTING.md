# Porting a Fabric mod to Calcite

Calcite runs no Java, so a Fabric mod has to be rewritten in Rust against `calcite-mod-api` (`crates/mod-api`). The API
copies Fabric API's events and their meaning, so a mod built on Fabric API mostly ports line by line. A mod built on
Mixin needs an event here that does the same job, or a new one.

Only server-side mods port. Client-only mods, such as LambDynamicLights, need no port: players install them on their
own client and they work on any server, Calcite included. Mods that only add data, such as recipes or loot tables, become
datapacks. Performance mods are not needed.

## Adding a mod to the build

1. Create `mods/<name>/` as a library crate that depends on `calcite-mod-api` (copy `mods/welcome/Cargo.toml`).
2. Write a struct that implements `Mod`: `id()` names it, `init()` registers its events and commands.
3. Add the crate to `crates/mods/Cargo.toml` and list it in `crates/mods/src/lib.rs`, by id, with the entrypoint the
   original starts from (its `fabric.mod.json`): mods run as Fabric runs them, every `main` one by id, then every
   `server` one by id, so commands and listeners register in Fabric's order.
4. Build the server with the feature: `cargo build --release -p calcite-server --features mods`.

Without `--features mods` the server is upstream Calcite: every hook compiles to nothing.

Every listed mod loads unless `config/calcite-mods.toml` turns it off, except the examples (`welcome`, `claims`), which
would change a server that moved from Fabric and load only when asked for:

```toml
disabled = ["homes"]
enabled = ["welcome", "claims"]
```

The `CALCITE_MODS` environment variable, a comma-separated list of ids, names the only mods to load; set it empty to load
none.

## Fabric to Calcite

| Fabric | Calcite |
|---|---|
| `ModInitializer.onInitialize` | `Mod::init(&mut self, registrar)` |
| `ServerLifecycleEvents.SERVER_STARTED` | `registrar.on_server_started` |
| `ServerLifecycleEvents.SERVER_STOPPING` | `registrar.on_server_stopping` |
| `ServerLifecycleEvents.SERVER_STARTING` and `ServerLevelEvents.LOAD` | `registrar.on_server_starting`, once the levels are loaded and before "Done" |
| `ServerLevelEvents.UNLOAD` and `ServerLifecycleEvents.SERVER_STOPPED` | `registrar.on_server_stopped`, after the final save |
| `ServerTickEvents.START_SERVER_TICK` / `END_SERVER_TICK` | `on_start_server_tick` / `on_end_server_tick` |
| `ServerPlayConnectionEvents.JOIN` / `DISCONNECT` | `on_join` / `on_disconnect` |
| `PlayerBlockBreakEvents.BEFORE` / `AFTER` | `on_before_block_break` (return `false` to refuse) / `on_after_block_break` |
| `AttackBlockCallback` | `on_attack_block` |
| `UseBlockCallback` | `on_use_block` |
| `UseItemCallback` | `on_use_item` |
| `UseEntityCallback` | `on_use_entity` |
| `AttackEntityCallback` | `on_attack_entity` |
| `ActionResult.PASS` / `SUCCESS` / `CONSUME` / `FAIL` | `ActionResult::Pass` / `Success` / `Consume` / `Fail` |
| `ServerMessageEvents.ALLOW_CHAT_MESSAGE` / `CHAT_MESSAGE` | `on_allow_chat_message` / `on_chat_message` |
| Mixin into `sendPlayerChatMessage` (No Chat Reports, chat formatters) | `on_send_chat_message`, answering `ChatDelivery` |
| Mixin into `PlayerList.canPlayerLogin` that turns players away | `registrar.on_allow_login(\|m, ctx, login\| ...)`, answering `Some(reason)`; runs after bans, the whitelist and the player limit, and the player never joins |
| `CommandRegistrationCallback.EVENT.register(...)` | `registrar.command("name", \|node\| ...)` |
| `literal("x")`, `argument("y", type)`, `.then`, `.executes` | the same names on `Node`; `.literal(name, build)` and `.argument(name, type, build)` nest |
| `.requires(source -> source.hasPermissionLevel(2))` | `.requires_level(2)` |
| `.requires(Permissions.require("mod.node", 2))` | `.requires_permission("mod.node", 2)` |
| `Permissions.check(player, "mod.node", 2)` | `ctx.has_permission(player, "mod.node", 2)` |
| `StringArgumentType.word()` / `string()` / `greedyString()` | `ArgType::Word` / `QuotedString` / `GreedyString` |
| `IntegerArgumentType`, `DoubleArgumentType`, `BoolArgumentType` | `ArgType::Integer`, `Double`, `Bool` |
| `EntityArgument.player()` / `players()` | `ArgType::Player` / `Players`, read with `context.player` / `players` |
| `BlockPosArgument`, `Vec3Argument`, `MessageArgument` | `ArgType::BlockPos`, `Vec3`, `Message` |
| `source.getPlayerOrThrow()` | `context.player_source()?` |
| `source.sendFeedback(() -> text, broadcastToOps)` | `context.reply(text)` / `context.reply_to_ops(text)` |
| `throw new SimpleCommandExceptionType(...)` | `return Err(CommandError::new(text))` |
| `PersistentState` / `getOrCreate` | `registrar.saved_data(\|m\| &mut m.field)`, kept in `<world>/data/calcite_mods/<id>.json` |
| A config file in `config/` | `calcite_mod_api::config::load_or_create("<mod>/<file>.json")` |
| `player.sendMessage(text, false)` / `(text, true)` | `ctx.send_message(id, &text)` / `ctx.send_action_bar(id, &text)` |
| `server.getPlayerManager().broadcast(text, false)` | `ctx.broadcast(&text)` |
| `player.teleport(world, x, y, z, yaw, pitch)` | `ctx.teleport(id, &level, [x, y, z], Some([yaw, pitch]))` |
| `player.giveItemStack(stack)` | `ctx.give(id, &ItemSpec::new("minecraft:diamond", 1))` |
| `player.networkHandler.disconnect(text)` | `ctx.kick(id, &text)` |
| `server.getCommandManager().executeWithPrefix(source, cmd)` | `ctx.run_command(cmd)` |
| `world.getBlockState(pos)` / `setBlockState` | `ctx.block(&level, pos)` / `ctx.set_block(&level, pos, "minecraft:stone")` |
| `server.execute(...)` later, or a tick counter | `ctx.schedule(ticks, \|m, ctx\| ...)` |
| `ServerPlayNetworking.send` | `ctx.send_payload(id, "mod:channel", &bytes)` |
| `ServerPlayNetworking.registerGlobalReceiver` | `registrar.on_payload("mod:channel", \|m, ctx, payload\| ...)` |
| `ServerPlayNetworking.registerReceiver` at `ServerPlayConnectionEvents.INIT` | `registrar.on_connection_payload`: handled as `on_payload`, but announced after the global receivers, as Fabric does |
| `ServerPlayNetworking.unregisterReceiver(handler, channel)` | `ctx.unregister_channel(player, "mod:channel")` |
| `buf.writeNbt(tag)` / NBT in a payload or file | `calcite_mod_api::nbt`: `nbt::write_any(Some(&tag), &mut bytes)`; `Compound::into_java_order` for Java's key order |
| `player.getEnderChestInventory().storeAsSlots(...)` | `ctx.ender_chest(player)`, a list of filled slots as vanilla saves them |
| Mixin on `PlayerEnderChestContainer.setChanged` | `registrar.on_ender_chest_changed(\|m, ctx, player\| ...)` |
| `ServerEntityLevelChangeEvents.AFTER_PLAYER_CHANGE_LEVEL` | `registrar.on_player_change_level(\|m, ctx, player\| ...)` |
| Mixins on `ExperienceOrb` (merging, `tryMergeToExisting`, `playerTouch`, saved data) | `registrar.experience_orb_rules(rules)`, a `content::ExperienceOrbRules` with an extra NBT slot per orb |
| Mixin at the head of `PlayerList.sendLevelInfo` | `registrar.on_send_level_info(\|m, ctx, player\| ...)`: on joining, respawning and changing dimension, before the border, time, spawn and weather |
| Mixin at the tail of `PlayerList.placeNewPlayer` | `registrar.on_player_placed(\|m, ctx, player\| ...)`: after the whole join, where `on_join` is Fabric's earlier `JOIN` |
| Mixin at the head of `Player.tick` | `registrar.on_player_tick(\|m, ctx, player\| ...)`, from the player's connection tick, as vanilla's `doTick` |
| Mixin at the head of `PlayerList.remove` | `registrar.on_player_removed(\|m, ctx, player\| ...)`: after the "left the game" message, where `on_disconnect` is Fabric's earlier `DISCONNECT` |
| Mixins at the head of `PlayerList.op` / `deop` | `registrar.on_op_change(\|m, ctx, player\| ...)`, for a player in the game, by command or the management server |
| `server.getWorldPath(LevelResource.ROOT)` | `ctx.world_dir()` |
| `DimensionType.getStorageFolder(level, root)` | `ctx.level_dir(&level)`, the folder holding `region/` |
| A `TicketType` of the mod's own and `ServerChunkCache.getChunkFutureMainThread(x, z, FULL, true)` | `ctx.load_chunk(&level, x, z)`, answering a request id; `registrar.on_chunk_loaded(\|m, ctx, loaded\| ...)` once it is full, and the server then removes the ticket |
| `ChunkHolder.getLatestStatus() == FULL` | `ctx.chunk_loaded(&level, x, z)` |
| `level.getWorldBorder()` centre and size | `ctx.world_border(&level)` |
| `level.getRespawnData()` | `ctx.spawn()` |
| `server.getMaxWorldSize()`, `SharedConstants.getCurrentVersion().dataVersion()` | `ctx.max_world_size()`, `ctx.data_version()` |
| `ServerBossEvent`: `setVisible`, `addPlayer` / `removePlayer`, `setName`, `setProgress`, `removeAllPlayers` | `ctx.show_boss_bar(id, &bar, &viewers)`, applied in that order, and `ctx.remove_boss_bar(id)` |
| `.suggests((context, builder) -> ...)` on an argument | `.suggests(\|request\| Suggested { start, texts })`; clients ask the server (`minecraft:ask_server`) |
| `UuidArgument.uuid()` | `ArgType::Uuid`, read with `context.uuid` |
| `source.sendFailure(text)` without failing the command | `context.fail(text)` |
| `dispatcher.getSmartUsage(root.getChild("cmd"), source)` | `ctx.command_usage("cmd", &context.source)` |
| `player.getDisplayName()` | `ctx.display_name(id)`: team formatting, hover and click as vanilla gives them |
| `server.getLocalIp()`, `server.getPort()`, `server.usesAuthentication()` | `ctx.server_ip()`, `ctx.server_port()`, `ctx.online_mode()` |
| `level.getBiomeManager().biomeZoomSeed`, `dimensionType().coordinateScale()` | `ctx.hashed_seed()`, `ctx.coordinate_scale(&level)` |
| `ServerChunkEvents.CHUNK_LOAD` | `registrar.on_chunk_load(\|m, ctx, event\| ...)`: `event.chunk` is a frozen `ChunkSnapshot` (`ChunkData`: blocks, biomes, `findBlockLightSources`) a mod's threads may keep |
| A mixin on `ChunkMap.save` for full chunks | `registrar.on_chunk_save(\|m, ctx, event\| ...)`, with the chunk as it was saved |
| `BlockState` facts (`isAir`, `getLightEmission`, `canOcclude`, `propagatesSkylightDown`, fluid, collision and outline shapes, block tags) and the biome registry | `ctx.block_states()` (by the state ids `ChunkData::block` gives), `ctx.biome_names()` |
| `dimensionType().hasSkyLight()`, `getMinY()` and `getHeight()` | `ctx.has_sky_light(&level)`, `ctx.level_bounds(&level)` |
| `IOWorker.load` and parsing a chunk's NBT off the server thread | `ctx.saved_chunks(&level)`: `read(x, z)` gives a `SavedChunk` (blocks and biomes whatever the status, the stored position, each section's light arrays); `biomes_only(x, z)` gives an all-air chunk with the generator's biomes, saving nothing |
| `ColumnPosArgument.columnPos()` | `ArgType::ColumnPos`, read with `context.block_pos(name)` (y is 0) |
| `FabricLoader.getInstance().isModLoaded(id)` | `registrar.mod_loaded(id)`, in `init` or later |
| `player.experienceLevel`, `player.giveExperienceLevels(-n)` | `ctx.experience_level(player)`, `ctx.take_experience_levels(player, n)` (never below 0) |
| Another mod's API events (`ChunkyAPI.onGenerationProgress(listener)`) | `registrar.on_signal("chunky:generation_progress", \|m, ctx, signal\| ...)`: `signal.args` holds the event's fields as the sending mod lists them |
| A mod's own events for other mods (its event bus calling subscribers) | `ctx.signal(name, args)`: the listening mods run before it returns |
| Mixins on `ServerboundChatPacket`, `ServerboundChatCommandSignedPacket` and `ServerboundChatSessionUpdatePacket.handle` and on `PlayerList.verifyChatTrusted` that keep chat unsigned | `registrar.unsigned_chat_only()`: session updates ignored, signatures taken off as chat arrives, all chat trusted (no `[Not Secure]` in the console) |
| A chat session update a client sent | `registrar.on_chat_session(\|m, ctx, player\| ...)`, with `unsigned_chat_only` |
| Logging while the server writes its status ping answer | `registrar.log_status_replies(line)`, logged from the thread that answers |
| Logging from a payload codec or `DISCONNECT`, which Fabric runs on the Netty thread | `ctx.network_thread(player)` names that thread for `ctx.remote().log(...)` |
| `player.getEyePosition()`, `player.getCamera()` | `PlayerInfo::eye_position()`, `PlayerInfo.camera` |
| Threads of the mod's own sending packets or logging (`new Thread(...)`) | `ctx.remote()`, an `Arc<dyn Remote>` any thread may use: `send_payload` and `send_action_bar` go out at once, `send_message` as soon as the server thread is free, and `log(thread, level, line)` logs as the named thread |
| `Component.translatable(key, 5)` / `(key, 5L)`, a number argument | `Text::translatable(key, vec![Text::int(5)])` / `Text::long(5)`, sent as a number |
| `Component.translatableWithFallback(key, fallback)` | `Text::translatable(key, args).fallback(fallback)` |
| `DimensionArgument.dimension()` | `ArgType::Dimension`, read as a string: like Fabric, it does not check that the level exists |
| `Text.literal("x").formatted(Formatting.GOLD)` | `Text::literal("x").color(Color::Gold)` |
| `LOGGER.info(...)` | `ctx.info(...)` / `ctx.warn(...)`, which mark the line with the mod id |
| `LOGGER.info(...)` in `onInitialize`, as the original words it | `registrar.log(LogLevel::Info, line)`, printed as written while the server starts |
| `LOGGER.info(...)` later, as the original words it | `ctx.log(LogLevel::Info, &line)`, printed as written |
| Server list "safe" flags, ping data | `registrar.status_field(name, value)` |
| Turning off `enforce-secure-profile` | `registrar.allow_unsigned_chat()` |
| Mixin making `state.is(Blocks.POWERED_RAIL)` true for a modded block | `registrar.block_behaves_like("mod:block", "minecraft:powered_rail")` |
| Mixin into `Player.actuallyHurt` after `getDamageAfterMagicAbsorb` (Collective's `ON_ENTITY_LIVING_DAMAGE_CALC`) | `registrar.player_damage(\|hit\| ...)`, which answers the new damage and any wear on a held item |
| Mixin into `AbstractMinecart.getMaxSpeed` / `MinecartBehavior.getMaxSpeed` | `registrar.minecart_max_speed(\|cart\| ...)` |
| `@ModifyConstant` on the `0.06` powered-rail push in `OldMinecartBehavior.moveAlongTrack` | `registrar.powered_rail_push(\|rail, push\| ...)` |

Players and blocks cross the API as plain values: `PlayerId` is the UUID, `LevelId` is the dimension's identifier,
blocks and items are their identifiers such as `minecraft:oak_log[axis=y]`.

## Where Calcite differs from Fabric

- State lives in the mod's own struct. Every callback gets `&mut self`, so there is no need for statics or
  `Rc<RefCell>`.
- `PlayerBlockBreakEvents.BEFORE` runs when the player starts hitting the block and again when they finish, so a refused
  block never shows cracks. Fabric runs it once, at the end.
- Refusing a use or a break puts the client back in step: the blocks are sent again with their block entities, and so is
  the inventory, in case the client predicted placing an item.
- `ALLOW_CHAT_MESSAGE` can refuse a message but not change it, because chat is signed. To format chat, refuse it and
  `broadcast` your own text, or answer `on_send_chat_message` with `ChatDelivery::System`.
- `run_command` called inside a command runs once that command finishes, as vanilla nests commands. `teleport` always
  runs at once.
- `on_join` runs where Fabric's `ServerPlayConnectionEvents.JOIN` does, early in the join: after the login and
  difficulty packets, before the abilities, so what it sends comes first. `minecraft:register` with the mods' channels
  follows it, in Fabric API's order: the global receivers in a `HashMap` in the order the mods register them, copied
  into the connection's map, then the connection's own, all copied into a `HashSet`.
- A mod that panics logs the error and the server goes on. Its other callbacks keep running.
- Custom payloads from client mods reach `on_payload` in play only, not during configuration. The server announces the
  mods' channels with `minecraft:register` when a player joins, which Fabric clients read to decide what they may send.

## Mods that add blocks and items

A mod that adds content needs a modpack build of the server, which takes the mod's blocks and items from a Fabric server
running it: see [MODDED-CONTENT.md](MODDED-CONTENT.md). The build already gives a modded block the vanilla behaviour of
the class it extends. The port adds what the mod's Mixins and code change:

- `block_behaves_like` for vanilla code that asks for a vanilla block by name. Only the checks a mod's Mixin widened
  need it; the block's own behaviour already follows its vanilla class.
- Hooks that run inside the game's tick, such as `minecart_max_speed` and `player_damage`, get no `Ctx` and do not borrow the mod: they are
  `Fn + Send + Sync`. State they share with the mod's commands goes in an `Arc`, with atomics or a `Mutex`. A hook that
  panics is logged once and ignored from then on.
- The mod's data needs nothing from the port: a modpack build carries the data packs Fabric API makes from the mods'
  jars, as Fabric loads them, and the mods' English text for the console.

## Testing a port

`calcite_mod_api::testing::FakeServer` records what a mod asks of the server. `server.run(&mut *loaded, player,
"home base")` runs a command line through the mod's command tree. See the tests in `mods/homes` and `mods/claims`.

The server test `crates/server/tests/mods.rs` starts the real server with every mod and plays through them with scripted
players:

```sh
cargo test --release -p calcite-server --features mods --test mods
```

## Ported so far

| Mod | Crate | Notes |
|---|---|---|
| Example: welcome message (loads only when enabled) | `mods/welcome` | `JOIN` and saved data |
| Homes | `mods/homes` | `/sethome`, `/home`, `/delhome`, `/homes`; each `/home` costs experience levels (`config/homes.toml`, 5 by default; `homes.free` in `permissions.toml` exempts a player) |
| Example: chunk claims (loads only when enabled) | `mods/claims` | every cancellable interaction event |
| [No Chat Reports](https://github.com/Aizistral-Studios/No-Chat-Reports) 2.22.0 (server side) | `mods/no_chat_reports` | everything its server half does: chat sessions ignored, with `demandOnClient` disconnecting players who start one; signatures taken off chat and signed commands; chat sent as system messages (`convertToGameMessage`); `enforce-secure-profile` read as off; `preventsChatReports` in the status ping; its debug log; the original `config/NoChatReports/NCR-Common.json`, written back at startup with the readme. Three `no-chat-reports` parity groups match the Fabric server. A settings file it cannot read leaves the defaults in place and the file alone, where NCR stops the game |
| [Copper Rails](https://modrinth.com/mod/copper-rails) 1.1.0 | `mods/copper_rails` | needs a modpack build; reads the original `config/copper_rails.properties`; the `copper-rails` parity group matches the Fabric server packet for packet |
| [ShulkerBoxTooltip](https://modrinth.com/mod/shulkerboxtooltip) 5.4.4 (server side) | `mods/shulker_box_tooltip` | reads and rewrites the original `config/shulkerboxtooltip.json5`; the `shulker-box-tooltip` parity groups match the Fabric server packet for packet, with each `enderChestSyncType` and with `clientIntegration` off |
| Passive Shield 4.1 (Serilum) | `mods/passive_shield` | a shield held but not raised takes a third of every hit; reads and rewrites the original `config/serilum/passiveshield.json`; the `passive-shield` parity groups match the Fabric server packet for packet, with the settings changed and turned off. Of its library, Collective, only the config file is here: no `/collective` command, config sync or update check. Private: its licence does not allow sharing the port |
| Players Time Limit (after [the mod](https://www.curseforge.com/minecraft/mc-mods/playerstimelimit) by TNTStudios) | `mods/players_time_limit` | a daily playtime limit for each day of the week, warnings, a countdown bar, a disconnect at zero and no way back in before the reset, and `/plt`; settings in `config/playertimelimit.toml`, read again by `/plt reload`. The mod exists for Minecraft 1.20.1 only and its licence allows no changes, so this is new code that does what the mod's page describes, with nothing to compare it with: `tests/mods/time_limit.rs` plays it on a real server. Different here: whoever does nothing for 10 minutes is warned and disconnected, to keep the rest of their day (`[afk]`; idle time still counts), a limit per weekday, TOML instead of YAML, `/plt check` for every player's own time, and `PLimitTime.bypass`, which only `permissions.toml` grants. Left out: the `PLimitTime.admin` node (`PLimitTime.command.*` grants every command; `PLimitTime.*` would exempt the player too) and the Java API |
| Simple Backpacks 5.2.1 (jupresson) | `crates/server/src/modded/backpacks`, the menu in `game/play/menu/backpack.rs` | the three backpacks as chest screens over the held stack, storage rules, dyeing, chest loot, burning, keeping or spilling on death, and the original `config/simplebackpacks.json`. Needs a modpack build with a private 26.4.1 build of the jar, as the mod has none. The seven `backpacks` parity groups match that jar on a Fabric server packet for packet. Differs on purpose: a backpack is 8 leather around a chest, and the next size 8 leather around the last (vanilla's transmute recipe, which keeps contents, name and dye), so the iron frames are items nothing makes or uses; and backpacks kept with `keepBackpackOnDeath` are saved with the player, where the mod loses them if the server stops before the respawn. Kept from the original: an off-hand backpack always drops, and with `allowNestedBackpacks` a number key can put the open backpack in itself, which loses it. Private: its licence does not allow sharing the port |
| [Immersive Aircraft](https://modrinth.com/mod/immersive-aircraft) 1.7.0 (GPL-3.0) | `crates/server/src/modded/aircraft` for the config, data and messages; `game/aircraft` and `game/entities/aircraft` for the aircraft; the menu in `game/play/menu/aircraft.rs` | all seven aircraft: seats and changing them, steering by the pilot's client, flight without a player pilot, engines, fuel and rockets, damage, crashes and repairs, wings that shots hit, upgrades, cargo and its menu, hoppers, the four weapons with bullets and tiny TNT, recipes, the advancement, statistics, and the original `config/immersive_aircraft.json`. Needs a modpack build with a private 26.4.1 build of the jar: the newest release is for 26.2. `docs/patches/immersive-aircraft-1.7.0-for-26.4.1.patch` is the difference from the author's `26.2` branch; that build leaves out gamepads through Controlify (whose new version changed its API) and MidnightControls (which has no 26.4 release), and keeps Controllable's. One difference is deliberate: a spectator who clicks an aircraft gets nothing, where the mod fails with an error and Fabric disconnects them. The `aircraft` parity groups compare it with that jar on a Fabric server |
| [Clumps](https://modrinth.com/mod/clumps) 26.4.1 | `mods/clumps` | the `clumps` parity group matches the Fabric server, orb movement aside (see below) |
| [Xaero's Minimap](https://modrinth.com/mod/xaeros-minimap) 26.6.4 and [World Map](https://modrinth.com/mod/xaeros-world-map) 1.47.5 (server side), with XaeroLib 1.8.12 | `mods/xaero`: three mods, `xaerolib`, `xaerominimap`, `xaeroworldmap` | needs a modpack build for the status effects; reads and writes the original `config/xaero/` configs, server profiles and `xaeromap.txt`; the `xaero` and `xaero-tracking` parity groups match the Fabric server. Differs where the crate's docs say: profile creation needs operator level 2 and a plain file name |
| [Simple Voice Chat](https://modrinth.com/plugin/simple-voice-chat) 2.6.28+26.4.1 (server side) | `mods/voice_chat` | the voice server on UDP (AES-GCM per player, authentication, connection checks, keep-alives, time-outs and reconnects, outside pings), proximity, whispers, spectators, normal, open and isolated groups, `/voicechat` with `help`, `test`, `invite`, `join` and `leave`, the `voicechat.*` permission nodes, `force_voice_chat` and the packet rate limit; reads and rewrites the original `config/voicechat/` files. The `voicechat` and `voicechat-config` parity groups play the mod's client on UDP and match the Fabric server, console and config files included. Not ported: the plugin API, vanish mods, ViaVersion mappings |
| [Chunky](https://modrinth.com/mod/chunky) 1.5.120 | `mods/chunky` | every `/chunky` command, in Chunky's 28 languages; reads and writes the original `config/chunky/` (config, tasks, `tasks.log`); chunks load through the server's chunk system with a ticket of their own. The `chunky` parity group matches the Fabric server, the generated chunks and the `debug map` images included. Of the API other mods call, `onGenerationProgress` is the `chunky:generation_progress` signal (`Progress::signal_args`), which Distant Horizons listens for. Not ported: ChunkyBorder's `border` commands (a separate mod) and the rest of the Java API |
| [Distant Horizons](https://modrinth.com/mod/distanthorizons) 3.5.0 (server side) | `mods/distant_horizons` | the handshake, session configs, level keys; LODs built from loaded, saved and on-disk chunks into DH's own `DistantHorizons.sqlite`, served with splits, rate limits, bandwidth limits and sync on load; real-time updates; the original `config/DistantHorizons.toml`, read and rewritten as DH writes it; `/dh` (config, help, debug, pregen); its Chunky support. Five `distant-horizons` parity groups match the Fabric server. Runs every generator mode as `PRE_EXISTING_ONLY`: terrain nobody generated stays out (`docs/DH-SERVER-PLAN.md`) |
| Sit 1.5.3 (bl4ckscor3) | `crates/server/src/modded/sit`, the seat in `game/entities/sit.rs` | sitting on bottom slabs, upright stairs and half a bed, standing up where the player was, getting up when the block is broken, no build-limit message for a click the server refuses, and the original `config/sit-synced.toml`, synced to clients. The nine `sit` parity groups match the Fabric server packet for packet. Needs a modpack build with Sit; Forge Config API Port, the Fabric library it needs, is inside the Aether's jar. **One difference, on purpose:** the mod keeps a seat whose player teleported, changed dimension or died, and nobody can sit on that block until a restart. Here a seat with nobody on it goes at once, an empty one from `/summon` too (`tests/mods/seats.rs`). Settings are read at the start only, and a corrected file leaves no `.bak` |

### Flying up into the Aether

In neither mod: Calcite's own, in builds with both the Aether and Immersive Aircraft (gliding needs only the Aether).
It works with any client that has the mods; how smoothly the engine runs on depends on the pilot's jar, see below. The
code is `crates/server/src/game/aether_climb.rs`, and `game/entities/aircraft/crossing.rs` for what an aircraft keeps.

- A ridden aircraft, or a player gliding on an elytra, at Y 400 or higher in the Overworld goes to the Aether at the
  same X and Z, with its riders, seats, rotation and speed. Flying below the Aether still puts it at the top of the
  Overworld, as the Aether does.
- It arrives at Y -64, or the first height above with room for the whole aircraft. The private Aether jar (1.5.11+1) makes
  the dimension 128 blocks deeper, from Y -128, for room to fly in below the islands. The land stays where it was: large
  aerclouds and Bronze dungeons count from its bottom (Y 0), and so do natural spawns, aerwhales and zephyrs
  (`Level::lowest_land`, the jar's `AetherDimensions.lowestLand`). A world whose Aether was made before that does not fit.
- A few small aerclouds between Y -40 and -8 (the jar's placed feature `aether:low_aercloud`) show new arrivals the way up.
- The throttle is kept both ways, and clients hear of it with the new aircraft. Immersive Aircraft does not save it, so on
  Fabric the engine stops at a crossing, and here it still does in a portal.
- The engine's power is the pilot's client's own. The private jar takes it over from the throttle when an aircraft is new
  to the client (`EngineVehicle.tick`), so nothing sinks: on a real client a warship lost less than half a block. Builds of
  that jar from before 2026-12-29 can still join, but start the engine again from nothing and sink first: a biplane
  5 blocks, an airship 20 and a warship 41. The room kept free below an arrival is for them.
- An empty aircraft does not climb, and one that falls out of the Aether is lost, as with the Aether on Fabric.
- `config/aether-climb.toml` has `enabled`, `climb_height` (at least 336, so that nothing bounces off the top of the
  Overworld) and `arrival_height` (-112 to 256). A value outside its range gets a warning in the log and the default.

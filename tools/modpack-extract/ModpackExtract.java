package calcite.extract;

import java.io.IOException;
import java.io.InputStream;
import java.io.PrintWriter;
import java.io.StringWriter;
import java.lang.reflect.InvocationTargetException;
import java.net.URL;
import java.net.URLClassLoader;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardCopyOption;
import java.util.ArrayList;
import java.util.Collection;
import java.util.Comparator;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.TreeSet;
import java.util.concurrent.CompletableFuture;
import java.util.stream.Stream;
import javax.tools.JavaCompiler;
import javax.tools.StandardJavaFileManager;
import javax.tools.ToolProvider;

import com.google.gson.GsonBuilder;
import com.google.gson.JsonArray;
import net.fabricmc.api.ModInitializer;
import net.fabricmc.fabric.api.event.lifecycle.v1.ServerLifecycleEvents;
import net.minecraft.ChatFormatting;
import net.minecraft.core.HolderLookup;
import net.minecraft.data.CachedOutput;
import net.minecraft.data.DataProvider;
import net.minecraft.data.PackOutput;
import net.minecraft.data.info.BiomeParametersDumpReport;
import net.minecraft.data.info.BlockListReport;
import net.minecraft.data.info.PacketReport;
import net.minecraft.data.info.RegistryComponentsReport;
import net.minecraft.data.info.RegistryDumpReport;
import net.minecraft.network.chat.Component;
import net.minecraft.network.chat.contents.TranslatableContents;
import net.minecraft.server.MinecraftServer;
import net.minecraft.server.dedicated.DedicatedServer;
import net.minecraft.server.packs.PackResources;
import net.minecraft.server.packs.PackType;
import net.minecraft.server.packs.repository.KnownPack;
import net.minecraft.server.packs.repository.Pack;
import net.minecraft.server.packs.repository.PackCompatibility;
import net.minecraft.server.packs.repository.PackSource;
import io.netty.buffer.Unpooled;
import net.minecraft.resources.Identifier;
import net.minecraft.world.item.crafting.Recipe;
import net.minecraft.advancements.Advancement;
import com.mojang.serialization.JsonOps;
import com.google.gson.JsonElement;
import net.minecraft.locale.Language;
import net.minecraft.network.FriendlyByteBuf;
import net.minecraft.network.codec.StreamCodec;
import net.minecraft.world.level.storage.LevelResource;

/**
 * Runs once on a Fabric server that has a modpack installed, then stops it. It writes the vanilla reports Calcite's
 * build reads, built from the live (modded) registries, and runs Calcite's extractors against the live game, so a
 * modpack build of Calcite knows the mods' blocks and items. tools/modpack-extract.sh sets it up and runs it.
 *
 * <p>System properties: {@code calcite.extract.out} is the modpack directory, holding {@code jobs/} as the build wrote
 * them; {@code calcite.extract.classpath} is the vanilla classpath to compile the extractors against.
 */
public final class ModpackExtract implements ModInitializer {
    @Override
    public void onInitialize() {
        String out = System.getProperty("calcite.extract.out");
        if (out == null) {
            return;
        }
        ServerLifecycleEvents.SERVER_STARTED.register(server -> {
            Path pack = Path.of(out);
            String status;
            try {
                reports(server, pack);
                modPacks(server, pack);
                runtimeEntries(server, pack);
                modTranslations(pack);
                registryEntries(server, pack);
                syncedRegistries(pack);
                channels(pack);
                wunderDefinitions(pack);
                featureOrder(server, pack);
                extract(pack, System.getProperty("calcite.extract.classpath", ""));
                status = "ok\n";
            } catch (Throwable failure) {
                StringWriter trace = new StringWriter();
                failure.printStackTrace(new PrintWriter(trace));
                status = trace.toString();
                failure.printStackTrace();
            }
            try {
                Files.createDirectories(pack.resolve("extracted"));
                Files.writeString(pack.resolve("extracted/status.txt"), status);
            } catch (IOException failure) {
                failure.printStackTrace();
            }
            server.halt(false);
        });
    }

    /** The reports Calcite's build reads, as vanilla's data generator writes them, from the server's registries. */
    private static void reports(MinecraftServer server, Path pack) {
        PackOutput output = new PackOutput(pack);
        CompletableFuture<HolderLookup.Provider> registries = CompletableFuture.completedFuture(server.registryAccess());
        List<DataProvider> providers = List.of(
            new RegistryDumpReport(output),
            new BlockListReport(output, registries),
            new RegistryComponentsReport(output, registries),
            new PacketReport(output),
            new BiomeParametersDumpReport(output, registries));
        for (DataProvider provider : providers) {
            provider.run(CachedOutput.NO_CACHE).join();
        }
    }

    /**
     * The data packs Fabric API makes from the mods' {@code data/} folders, written to {@code packs/} for the build to
     * put into Calcite: {@code packs/index.tsv} lists each pack as id, mod name, mod version and description (with a fifth field, {@code key}, when that is a translation key), and
     * {@code packs/<id>/data/} holds its files. Fabric names each pack after its mod, titles it {@code Fabric Mod
     * "<name>"}, describes it with the mod id, hides it from {@code /datapack} and enables it right after vanilla. Calcite
     * rebuilds those parts itself, so this stops on any pack that differs from them. Packs a mod offers beside its own,
     * which players can turn on and off, go to {@code packs/builtin.tsv} as id, title key, description key and whether
     * new worlds enable them; those registered through Fabric API add the mod's name and version, and their title is text.
     */
    private static void modPacks(MinecraftServer server, Path pack) throws IOException {
        Path root = pack.resolve("packs");
        deleteTree(root);
        Files.createDirectories(root);
        Map<String, String> lines = new HashMap<>();
        TreeSet<String> builtIn = new TreeSet<>();
        for (Pack available : server.getPackRepository().getAvailablePacks()) {
            PackSource source = available.getPackSource();
            if (source == PackSource.BUILT_IN || source == PackSource.FEATURE || source == PackSource.WORLD) {
                continue;
            }
            String id = available.getId();
            Component decorated = source.decorate(Component.literal(id));
            Component optional = Component.translatable("pack.nameAndSource", Component.literal(id), Component.translatable("pack.source.builtin")).withStyle(ChatFormatting.GRAY);
            if (decorated.equals(optional)) {
                builtIn.add(String.join("\t", id, key(id, available.getTitle()), key(id, available.getDescription()), String.valueOf(source.shouldAddAutomatically())) + "\n");
                check(id, "optional", !available.isRequired());
                check(id, "listed", !hidden(available));
                check(id, "not fixed in place", !available.isFixedPosition());
                check(id, "placed at the top", available.getDefaultPosition() == Pack.Position.TOP);
                check(id, "compatible", available.getCompatibility() == PackCompatibility.COMPATIBLE);
                check(id, "without features", available.getRequestedFeatures().isEmpty());
                check(id, "not a known pack", available.location().knownPackInfo().isEmpty());
                packData(available, root);
                continue;
            }
            if (source.getClass().getName().equals("net.fabricmc.fabric.impl.resource.pack.BuiltinModPackSource")) {
                builtIn.add(fabricBuiltIn(available, root) + "\n");
                continue;
            }
            Component expected = Component.translatable("pack.nameAndSource", Component.literal(id), Component.translatable("pack.source.fabricmod"));
            if (!decorated.equals(expected)) {
                throw new IllegalStateException("pack " + id + " is not a Fabric mod pack: " + decorated);
            }
            if (!(available.getTitle().getContents() instanceof TranslatableContents title)
                || !title.getKey().equals("pack.name.fabricMod") || title.getArgs().length != 1 || !(title.getArgs()[0] instanceof String name)) {
                throw new IllegalStateException("pack " + id + " has an unexpected title: " + available.getTitle());
            }
            // The mod id, unless the mod's own pack.mcmeta gives a translation key.
            String description = available.getDescription().getString();
            String descriptionKind = "text";
            if (available.getDescription().getContents() instanceof TranslatableContents translated) {
                description = translated.getKey();
                descriptionKind = "key";
            }
            Component rebuilt = descriptionKind.equals("key") ? Component.translatable(description) : Component.literal(description);
            if (!available.getDescription().equals(rebuilt)) {
                throw new IllegalStateException("pack " + id + " has an unexpected description: " + available.getDescription());
            }
            KnownPack known = available.location().knownPackInfo().orElseThrow(() -> new IllegalStateException("pack " + id + " is not a known pack"));
            if (!known.namespace().equals("vanilla") || !known.id().equals(id)) {
                throw new IllegalStateException("pack " + id + " is known as " + known);
            }
            // Required packs come back on every rebuild of the selection, at the top; Fabric then moves its hidden packs
            // right after vanilla, which is where Calcite puts them.
            check(id, "required", available.isRequired());
            check(id, "hidden", hidden(available));
            check(id, "not fixed in place", !available.isFixedPosition());
            check(id, "placed at the top", available.getDefaultPosition() == Pack.Position.TOP);
            check(id, "compatible", available.getCompatibility() == PackCompatibility.COMPATIBLE);
            check(id, "without features", available.getRequestedFeatures().isEmpty());
            for (String field : List.of(id, name, known.version(), description)) {
                if (field.contains("\t") || field.contains("\n")) {
                    throw new IllegalStateException("pack " + id + " has a tab or line break in " + field);
                }
            }
            packData(available, root);
            lines.put(id, String.join("\t", id, name, known.version(), description) + (descriptionKind.equals("key") ? "\tkey" : "") + "\n");
        }
        // In the order Fabric lists them in the default for initial-enabled-packs, which Calcite's default follows.
        StringBuilder index = new StringBuilder();
        for (String id : ((DedicatedServer) server).getProperties().initialDataPackConfiguration.getEnabled()) {
            String line = lines.remove(id);
            if (line != null) {
                index.append(line);
            }
        }
        if (!lines.isEmpty()) {
            throw new IllegalStateException("mod packs missing from initial-enabled-packs: " + lines.keySet());
        }
        Files.writeString(root.resolve("index.tsv"), index.toString());
        Files.writeString(root.resolve("builtin.tsv"), String.join("", builtIn));
    }

    /**
     * The recipes and advancements a mod adds with code while data packs load, which no pack has a file for (Better End's
     * potions, through WunderLib). They go into the lowest mod pack as files, since any pack may define them itself.
     */
    private static void runtimeEntries(MinecraftServer server, Path pack) throws IOException {
        var context = server.registryAccess().createSerializationContext(JsonOps.INSTANCE);
        Map<Identifier, JsonElement> added = new java.util.TreeMap<>();
        for (net.minecraft.world.item.crafting.RecipeHolder<?> recipe : server.getRecipeManager().getRecipes()) {
            Recipe<?> value = recipe.value();
            Identifier file = recipe.id().identifier().withPath(path -> "recipe/" + path + ".json");
            if (server.getResourceManager().getResource(file).isEmpty()) {
                added.put(file, Recipe.DIRECT_CODEC.encodeStart(context, value).getOrThrow());
            }
        }
        for (var advancement : server.getAdvancements().getAllAdvancements()) {
            Identifier file = advancement.id().withPath(path -> "advancement/" + path + ".json");
            if (server.getResourceManager().getResource(file).isEmpty()) {
                added.put(file, Advancement.CODEC.encodeStart(context, advancement.value()).getOrThrow());
            }
        }
        if (added.isEmpty()) {
            return;
        }
        String index = Files.readString(pack.resolve("packs/index.tsv"));
        Path data = pack.resolve("packs").resolve(index.substring(0, index.indexOf('\t'))).resolve("data");
        for (var entry : added.entrySet()) {
            Path file = data.resolve(entry.getKey().getNamespace()).resolve(entry.getKey().getPath());
            Files.createDirectories(file.getParent());
            Files.writeString(file, entry.getValue().toString());
        }
    }

    /**
     * A pack a mod registered through Fabric API's {@code ResourceLoader.registerBuiltinPack}, as its line in
     * {@code packs/builtin.tsv}: the usual four fields, then the mod's name and version. Fabric titles it with its own id,
     * names the mod as its source, and turns it on in worlds that don't know it only if the mod asked for that.
     */
    private static String fabricBuiltIn(Pack available, Path root) throws IOException {
        String id = available.getId();
        String mod;
        boolean automatic;
        try {
            Object source = available.getPackSource();
            mod = (String) source.getClass().getMethod("modId").invoke(source);
            try (Stream<PackResources> resources = available.open()) {
                PackResources opened = resources.findFirst().orElseThrow();
                Object activation = opened.getClass().getMethod("getActivationType").invoke(opened);
                automatic = (boolean) activation.getClass().getMethod("isEnabledByDefault").invoke(activation);
            }
        } catch (ReflectiveOperationException failure) {
            throw new IllegalStateException("pack " + id + " is not one Fabric API made", failure);
        }
        String title = id.replaceFirst(":", "/");
        check(id, "titled with its id", available.getTitle().equals(Component.literal(title)));
        check(id, "optional", !available.isRequired());
        check(id, "listed", !hidden(available));
        check(id, "not fixed in place", !available.isFixedPosition());
        check(id, "placed at the top", available.getDefaultPosition() == Pack.Position.TOP);
        check(id, "compatible", available.getCompatibility() == PackCompatibility.COMPATIBLE);
        check(id, "without features", available.getRequestedFeatures().isEmpty());
        KnownPack known = available.location().knownPackInfo().orElseThrow(() -> new IllegalStateException("pack " + id + " is not a known pack"));
        check(id, "known by its id", known.namespace().equals("vanilla") && known.id().equals(id));
        packData(available, root);
        return String.join("\t", id, title, key(id, available.getDescription()), String.valueOf(automatic), mod, known.version());
    }

    /** The translation key a pack's title or description is made of. */
    private static String key(String id, Component text) {
        if (text.getContents() instanceof TranslatableContents translated && text.equals(Component.translatable(translated.getKey()))) {
            return translated.getKey();
        }
        throw new IllegalStateException("pack " + id + " has text that is not a plain translation: " + text);
    }

    /** Writes a pack's data files to {@code packs/<id>/data/}. */
    private static void packData(Pack available, Path root) throws IOException {
        String id = available.getId();
        List<PackResources> opened;
        try (Stream<PackResources> resources = available.open()) {
            opened = resources.toList();
        }
        if (opened.size() != 1) {
            throw new IllegalStateException("pack " + id + " has overlays");
        }
        PackResources resources = opened.get(0);
        Path data = root.resolve(id).resolve("data");
        for (String namespace : resources.getNamespaces(PackType.SERVER_DATA).stream().sorted().toList()) {
            List<IOException> failures = new ArrayList<>();
            resources.listResources(PackType.SERVER_DATA, namespace, "", (location, contents) -> {
                Path file = data.resolve(location.getNamespace()).resolve(location.getPath());
                try (InputStream in = contents.get()) {
                    Files.createDirectories(file.getParent());
                    Files.copy(in, file, StandardCopyOption.REPLACE_EXISTING);
                } catch (IOException failure) {
                    failures.add(failure);
                }
            });
            if (!failures.isEmpty()) {
                throw failures.get(0);
            }
        }
        resources.close();
    }

    /**
     * The mods' English text, which Fabric API adds to the server's language over vanilla's ({@code LanguageMixin}), so
     * the console shows names, not keys. Written to {@code language/en_us.json} as {@code [key, text]} pairs in the
     * order Fabric applies them, the later winning, each as vanilla's {@code Language.loadFromJson} reads it.
     */
    private static void modTranslations(Path pack) throws Exception {
        Collection<?> files = (Collection<?>) Class.forName("net.fabricmc.fabric.impl.resource.ServerLanguageUtil").getMethod("getModLanguageFiles").invoke(null);
        JsonArray pairs = new JsonArray();
        for (Object file : files) {
            try (InputStream in = Files.newInputStream((Path) file)) {
                Language.loadFromJson(in, (key, text) -> {
                    JsonArray pair = new JsonArray();
                    pair.add(key);
                    pair.add(text);
                    pairs.add(pair);
                });
            }
        }
        Path out = pack.resolve("language/en_us.json");
        Files.createDirectories(out.getParent());
        Files.writeString(out, new GsonBuilder().disableHtmlEscaping().create().toJson(pairs));
    }

    /**
     * Fabric API's {@code data/fabric/registry_entries.dat}, which it writes into every world at startup: the modded
     * entries of the registries it checks saves against. It depends only on the mods, so Calcite writes these bytes.
     */
    private static void registryEntries(MinecraftServer server, Path pack) throws IOException {
        Path written = server.getWorldPath(LevelResource.DATA).resolve("fabric/registry_entries.dat");
        Path out = pack.resolve("fabric/registry_entries.dat");
        Files.createDirectories(out.getParent());
        Files.deleteIfExists(out);
        if (Files.exists(written)) {
            Files.copy(written, out);
        }
    }

    /**
     * The registries Fabric API's registry sync sends a client, in the order it sends them: {@code
     * RegistrySyncManager.createAndPopulateRegistryMap}, which takes every registry marked synced that has modded
     * entries, mods' own registries included, in the order of {@code BuiltInRegistries.REGISTRY}'s key set. Written to
     * {@code fabric/synced_registries.txt}, one id a line; empty when it sends nothing.
     */
    private static void syncedRegistries(Path pack) throws Exception {
        Class<?> manager = Class.forName("net.fabricmc.fabric.impl.registry.sync.RegistrySyncManager");
        Map<?, ?> map = (Map<?, ?>) manager.getMethod("createAndPopulateRegistryMap").invoke(null);
        StringBuilder lines = new StringBuilder();
        if (map != null) {
            for (Object registry : map.keySet()) {
                lines.append(registry).append('\n');
            }
        }
        Path out = pack.resolve("fabric/synced_registries.txt");
        Files.createDirectories(out.getParent());
        Files.writeString(out, lines.toString());
    }

    /**
     * The order each dimension's chunk generator places features in, step by step, as {@code FeatureSorter} built it
     * after Fabric applied the mods' biome modifications. Written to {@code fabric/feature_order.txt}, one line a feature:
     * dimension, step, global index and the placed feature's id. Calcite builds the same order from the biomes it loads;
     * this is what to compare it with when generation drifts.
     */
    private static void featureOrder(MinecraftServer server, Path pack) throws Exception {
        java.lang.reflect.Field field = net.minecraft.world.level.chunk.ChunkGenerator.class.getDeclaredField("featuresPerStep");
        field.setAccessible(true);
        net.minecraft.core.Registry<net.minecraft.world.level.levelgen.placement.PlacedFeature> placed =
            server.registryAccess().lookupOrThrow(net.minecraft.core.registries.Registries.PLACED_FEATURE);
        // The extraction server's own overworld is flat, so the normal preset's overworld stands in for a normal world:
        // its biomes are the registry's, which Fabric modified in place, and its order is built on first use.
        Map<String, net.minecraft.world.level.chunk.ChunkGenerator> generators = new java.util.LinkedHashMap<>();
        generators.put("minecraft:overworld", net.minecraft.world.level.levelgen.presets.WorldPresets.getNormalOverworld(server.registryAccess()).generator());
        for (net.minecraft.server.level.ServerLevel level : server.getAllLevels()) {
            if (level.dimension() != net.minecraft.world.level.Level.OVERWORLD) {
                generators.put(level.dimension().identifier().toString(), level.getChunkSource().getGenerator());
            }
        }
        StringBuilder lines = new StringBuilder();
        for (Map.Entry<String, net.minecraft.world.level.chunk.ChunkGenerator> generator : generators.entrySet()) {
            @SuppressWarnings("unchecked")
            List<net.minecraft.world.level.biome.FeatureSorter.StepFeatureData> steps =
                ((java.util.function.Supplier<List<net.minecraft.world.level.biome.FeatureSorter.StepFeatureData>>) field.get(generator.getValue())).get();
            for (int step = 0; step < steps.size(); step++) {
                List<net.minecraft.world.level.levelgen.placement.PlacedFeature> features = steps.get(step).features();
                for (int index = 0; index < features.size(); index++) {
                    String id = placed.getResourceKey(features.get(index)).map(key -> key.identifier().toString()).orElse("inline");
                    lines.append(generator.getKey()).append('\t').append(step).append('\t').append(index).append('\t').append(id).append('\n');
                }
            }
        }
        Path out = pack.resolve("fabric/feature_order.txt");
        Files.createDirectories(out.getParent());
        Files.writeString(out, lines.toString());
    }

    /**
     * The custom payload channels the Fabric server receives on, in its own order, as Fabric API's networking lists them
     * to clients: {@code fabric/configuration_channels.txt} in the configuration phase, {@code fabric/play_channels.txt}
     * in play.
     */
    private static void channels(Path pack) throws Exception {
        for (String phase : List.of("Configuration", "Play")) {
            Class<?> networking = Class.forName("net.fabricmc.fabric.api.networking.v1.Server" + phase + "Networking");
            Collection<?> receivers = (Collection<?>) networking.getMethod("getGlobalReceivers").invoke(null);
            StringBuilder lines = new StringBuilder();
            for (Object channel : receivers) {
                lines.append(channel).append('\n');
            }
            Files.writeString(pack.resolve("fabric/" + phase.toLowerCase(java.util.Locale.ROOT) + "_channels.txt"), lines.toString());
        }
        // The body of fabric:mod_protocol/request/v1 as ModProtocolManager.SyncConfigurationTask sends it.
        Class<?> manager = Class.forName("net.fabricmc.fabric.impl.modprotocol.ModProtocolManager");
        Class<?> request = Class.forName("net.fabricmc.fabric.impl.modprotocol.payload.ClientboundModProtocolRequestPayload");
        Object payload = request.getConstructor(List.class, boolean.class).newInstance(manager.getField("SYNCED_PROTOCOLS").get(null), true);
        @SuppressWarnings("unchecked")
        StreamCodec<FriendlyByteBuf, Object> codec = (StreamCodec<FriendlyByteBuf, Object>) request.getField("PACKET_CODEC").get(null);
        FriendlyByteBuf buffer = new FriendlyByteBuf(Unpooled.buffer());
        codec.encode(buffer, payload);
        byte[] body = new byte[buffer.readableBytes()];
        buffer.readBytes(body);
        Files.write(pack.resolve("fabric/mod_protocol_request.bin"), body);
    }

    /**
     * WunderLib's block and item definitions as its join check compares them ({@code DefinitionDigest}), in
     * {@code fabric/wunder_definitions.txt}: a line with a definition's key and canonical JSON, then a line starting
     * with a tab for each of its fields. The JSON escapes tabs and line ends.
     */
    private static void wunderDefinitions(Path pack) throws Exception {
        Path file = pack.resolve("fabric/wunder_definitions.txt");
        Files.deleteIfExists(file);
        Class<?> type;
        try {
            type = Class.forName("de.ambertation.wunderlib.block.impl.join.DefinitionDigest");
        } catch (ClassNotFoundException absent) {
            return;
        }
        Object digest = type.getMethod("loaded").invoke(null);
        StringBuilder lines = new StringBuilder();
        for (Object key : ((Map<?, ?>) type.getMethod("idHashes").invoke(digest)).keySet()) {
            lines.append(key).append('\t').append(type.getMethod("canonicalOf", String.class).invoke(digest, key)).append('\n');
            Map<?, ?> fields = (Map<?, ?>) type.getMethod("fields", String.class).invoke(digest, key);
            fields.forEach((path, value) -> lines.append('\t').append(path).append('\t').append(value).append('\n'));
        }
        Files.writeString(file, lines.toString());
    }

    private static void check(String id, String what, boolean holds) {
        if (!holds) {
            throw new IllegalStateException("pack " + id + " is not " + what + ", unlike Fabric's mod packs");
        }
    }

    /** Fabric API's {@code FabricPack.fabric$isHidden}: its mod packs are hidden and follow vanilla in and out. */
    private static boolean hidden(Pack pack) {
        try {
            return (boolean) pack.getClass().getMethod("fabric$isHidden").invoke(pack);
        } catch (ReflectiveOperationException failure) {
            throw new IllegalStateException("Fabric API's resource loader is missing", failure);
        }
    }

    private static void deleteTree(Path root) throws IOException {
        if (!Files.exists(root)) {
            return;
        }
        try (Stream<Path> paths = Files.walk(root)) {
            for (Path path : paths.sorted(Comparator.reverseOrder()).toList()) {
                Files.delete(path);
            }
        }
    }

    record Job(Path source, List<String> outputs) {
        String className() {
            String file = source.getFileName().toString();
            return file.substring(0, file.length() - ".java".length());
        }
    }

    /** Compiles every job's extractor and runs it, as the build would on vanilla, but against the modded game. */
    private static void extract(Path pack, String classpath) throws Exception {
        List<Job> jobs = new ArrayList<>();
        try (Stream<Path> files = Files.list(pack.resolve("jobs"))) {
            for (Path file : files.sorted().toList()) {
                List<String> lines = Files.readAllLines(file).stream().filter(line -> !line.isBlank()).toList();
                jobs.add(new Job(Path.of(lines.get(0)), lines.subList(1, lines.size())));
            }
        }
        Path extracted = pack.resolve("extracted");
        Files.createDirectories(extracted.resolve("sources"));
        Path classes = Files.createTempDirectory("calcite-modpack-extract");
        compile(jobs, classes, classpath);
        URL[] urls = {classes.toUri().toURL()};
        try (URLClassLoader loader = new URLClassLoader(urls, ModpackExtract.class.getClassLoader())) {
            List<String> plain = List.of(System.getProperty("calcite.extract.plain", "").split(","));
            IllegalStateException failures = null;
            for (Job job : jobs) {
                // Extractors that must describe the plain game run outside Fabric, from the script.
                if (plain.contains(job.source().getFileName().toString())) {
                    continue;
                }
                List<String> arguments = new ArrayList<>();
                for (String output : job.outputs()) {
                    if (output.startsWith("dir:")) {
                        Path dir = extracted.resolve(output.substring("dir:".length()));
                        Files.createDirectories(dir);
                        arguments.add(dir.toString());
                    } else {
                        arguments.add(extracted.resolve(output).toString());
                    }
                }
                try {
                    loader.loadClass(job.className()).getMethod("main", String[].class).invoke(null, (Object) arguments.toArray(String[]::new));
                } catch (InvocationTargetException failure) {
                    // Run the rest too, so one run shows everything the mods need.
                    IllegalStateException failed = new IllegalStateException(job.source() + " failed", failure.getCause());
                    if (failures == null) {
                        failures = failed;
                    } else {
                        failures.addSuppressed(failed);
                    }
                    continue;
                }
                Files.copy(job.source(), extracted.resolve("sources").resolve(job.source().getFileName()), StandardCopyOption.REPLACE_EXISTING);
            }
            if (failures != null) {
                throw failures;
            }
        }
    }

    private static void compile(List<Job> jobs, Path classes, String classpath) throws IOException {
        JavaCompiler compiler = ToolProvider.getSystemJavaCompiler();
        if (compiler == null) {
            throw new IllegalStateException("the server must run on a JDK, not a JRE, to compile the extractors");
        }
        List<String> options = List.of("-d", classes.toString(), "-proc:none", "-nowarn", "-cp", classpath);
        try (StandardJavaFileManager files = compiler.getStandardFileManager(null, null, null)) {
            List<Path> sources = jobs.stream().map(Job::source).toList();
            boolean compiled = compiler.getTask(null, files, null, options, null, files.getJavaFileObjectsFromPaths(sources)).call();
            if (!compiled) {
                throw new IllegalStateException("the extractors do not compile");
            }
        }
    }
}

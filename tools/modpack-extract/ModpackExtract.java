package calcite.extract;

import java.io.IOException;
import java.io.PrintWriter;
import java.io.StringWriter;
import java.lang.reflect.InvocationTargetException;
import java.net.URL;
import java.net.URLClassLoader;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardCopyOption;
import java.util.ArrayList;
import java.util.List;
import java.util.concurrent.CompletableFuture;
import java.util.stream.Stream;
import javax.tools.JavaCompiler;
import javax.tools.StandardJavaFileManager;
import javax.tools.ToolProvider;

import net.fabricmc.api.ModInitializer;
import net.fabricmc.fabric.api.event.lifecycle.v1.ServerLifecycleEvents;
import net.minecraft.core.HolderLookup;
import net.minecraft.data.CachedOutput;
import net.minecraft.data.DataProvider;
import net.minecraft.data.PackOutput;
import net.minecraft.data.info.BiomeParametersDumpReport;
import net.minecraft.data.info.BlockListReport;
import net.minecraft.data.info.PacketReport;
import net.minecraft.data.info.RegistryComponentsReport;
import net.minecraft.data.info.RegistryDumpReport;
import net.minecraft.server.MinecraftServer;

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
            for (Job job : jobs) {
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
                    throw new IllegalStateException(job.source() + " failed", failure.getCause());
                }
                Files.copy(job.source(), extracted.resolve("sources").resolve(job.source().getFileName()), StandardCopyOption.REPLACE_EXISTING);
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

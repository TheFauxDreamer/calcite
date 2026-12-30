import java.io.BufferedWriter;
import java.io.IOException;
import java.util.Locale;
import java.lang.reflect.Modifier;
import java.lang.reflect.Field;
import java.lang.reflect.Method;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import net.minecraft.SharedConstants;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.data.worldgen.features.NetherFeatures;
import net.minecraft.data.worldgen.placement.VegetationPlacements;
import net.minecraft.resources.ResourceKey;
import net.minecraft.server.Bootstrap;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.tags.TagKey;
import net.minecraft.util.RandomSource;
import net.minecraft.util.random.Weighted;
import net.minecraft.util.random.WeightedList;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.biome.Biome;
import net.minecraft.world.level.block.AttachedStemBlock;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.BonemealSource;
import net.minecraft.world.level.block.BonemealableBlock;
import net.minecraft.world.level.block.BonemealableFeaturePlacerBlock;
import net.minecraft.world.level.block.NetherFungusBlock;
import net.minecraft.world.level.block.TwistingVinesBlock;
import net.minecraft.world.level.block.WeepingVinesBlock;
import net.minecraft.world.level.block.ChangeOverTimeBlock;
import net.minecraft.world.level.block.CoralBlock;
import net.minecraft.world.level.block.CoralFanBlock;
import net.minecraft.world.level.block.CoralPlantBlock;
import net.minecraft.world.level.block.CoralWallFanBlock;
import net.minecraft.world.level.block.CropBlock;
import net.minecraft.world.level.block.FarmlandBlock;
import net.minecraft.world.level.block.GrassBlock;
import net.minecraft.world.level.block.GrowingPlantBlock;
import net.minecraft.world.level.block.GrowingPlantHeadBlock;
import net.minecraft.world.level.block.IceBlock;
import net.minecraft.world.level.block.SpeleothemBlock;
import net.minecraft.world.level.block.KelpBlock;
import net.minecraft.world.level.block.LayeredCauldronBlock;
import net.minecraft.world.level.block.MushroomBlock;
import net.minecraft.world.level.block.NyliumBlock;
import net.minecraft.world.level.block.SaplingBlock;
import net.minecraft.world.level.block.SpreadingSnowyBlock;
import net.minecraft.world.level.block.StemBlock;
import net.minecraft.world.level.block.TallGrassBlock;
import net.minecraft.world.level.block.WeatheringCopper;
import net.minecraft.world.level.block.grower.TreeGrower;
import net.minecraft.world.level.block.state.BlockState;

public class RandomTicks {
    static final int BLOCK_TICKING = 1;
    static final int FLUID_TICKING = 2;

    /** The class's simple name, or the full one of a mod's class that shares its simple name with a vanilla block class. */
    static String ruleName(Class<?> type) {
        String name = type.getSimpleName();
        if (!type.getName().startsWith("net.minecraft.")) {
            try {
                Class.forName("net.minecraft.world.level.block." + name, false, type.getClassLoader());
                return type.getName();
            } catch (ClassNotFoundException own) {
            }
        }
        return name;
    }

    static Object field(Object owner, Class<?> type, String name) throws ReflectiveOperationException {
        Field field = type.getDeclaredField(name);
        field.setAccessible(true);
        return field.get(owner);
    }

    static Object invoke(Object owner, String name) throws ReflectiveOperationException {
        Method method = GrowingPlantBlock.class.getDeclaredMethod(name);
        method.setAccessible(true);
        return method.invoke(owner);
    }

    static String declaring(Class<?> type, String name, Class<?>... parameters) {
        for (Class<?> current = type; current != null; current = current.getSuperclass()) {
            try {
                current.getDeclaredMethod(name, parameters);
                return ruleName(current);
            } catch (NoSuchMethodException missing) {
            }
        }
        throw new IllegalStateException(type + " has no " + name);
    }

    static int blockId(Object key) {
        @SuppressWarnings("unchecked")
        ResourceKey<Block> resource = (ResourceKey<Block>) key;
        return BuiltInRegistries.BLOCK.getId(BuiltInRegistries.BLOCK.getValue(resource));
    }

    static String quote(String text) {
        return '"' + text + '"';
    }

    @SuppressWarnings("unchecked")
    static String features(TreeGrower grower, String name) throws ReflectiveOperationException {
        StringBuilder list = new StringBuilder("[");
        for (Weighted<ResourceKey<?>> entry : ((WeightedList<ResourceKey<?>>) field(grower, TreeGrower.class, name)).unwrap()) {
            if (list.length() > 1) {
                list.append(',');
            }
            list.append('[').append(quote(entry.value().identifier().toString())).append(',').append(entry.weight()).append(']');
        }
        return list.append(']').toString();
    }

    @SuppressWarnings("unchecked")
    static int grownFrom(Block block) throws ReflectiveOperationException {
        if (!(block instanceof TallGrassBlock)) {
            return -1;
        }
        Method method = TallGrassBlock.class.getDeclaredMethod("getGrownBlock", BlockState.class);
        method.setAccessible(true);
        return BuiltInRegistries.BLOCK.getId((Block) method.invoke(null, block.defaultBlockState()));
    }

    /** What Better End's libraries keep in their blocks' fields: a vine's lengths, a terrain block's other blocks. */
    static void addModNumbers(Block block, List<Integer> numbers) throws ReflectiveOperationException {
        for (Class<?> type = block.getClass(); type != Block.class; type = type.getSuperclass()) {
            switch (type.getName()) {
                case "org.betterx.bclib.blocks.AbstractVineBlock" -> {
                    for (String length : List.of("maxGrowLength", "spaceBeneath", "growChance")) {
                        numbers.add((Integer) field(block, type, length));
                    }
                }
                case "de.ambertation.wunderlib.block.api.terrain.BaseTerrainBlock" -> {
                    numbers.add(BuiltInRegistries.BLOCK.getId((Block) block.getClass().getMethod("getBaseBlock").invoke(block)));
                    Block path = (Block) field(block, type, "pathBlock");
                    numbers.add(path == null ? -1 : BuiltInRegistries.BLOCK.getId(path));
                    numbers.add((Boolean) field(block, type, "spreads") ? 1 : 0);
                    Object next = block.getClass().getSimpleName().equals("PallidiumBlock") ? field(block, block.getClass(), "nextLevel") : null;
                    numbers.add(next == null ? -1 : BuiltInRegistries.BLOCK.getId((Block) next.getClass().getMethod("block").invoke(next)));
                }
                case "org.betterx.betterend.blocks.EndPathBlock" ->
                    numbers.add(BuiltInRegistries.BLOCK.getId((Block) field(block, type, "source")));
                default -> {
                }
            }
        }
    }

    static List<Field> growerFields() {
        List<Field> fields = new ArrayList<>();
        for (Field candidate : TreeGrower.class.getDeclaredFields()) {
            if (Modifier.isStatic(candidate.getModifiers()) && candidate.getType() == TreeGrower.class) {
                fields.add(candidate);
            }
        }
        return fields;
    }

    static String growerName(Object grower) throws ReflectiveOperationException {
        for (Field candidate : growerFields()) {
            if (candidate.get(null) == grower) {
                return candidate.getName().toLowerCase(Locale.ROOT);
            }
        }
        // A mod's grower, named after the first sapling that uses it.
        return moddedGrowers().entrySet().stream().filter(entry -> entry.getValue() == grower).findFirst()
            .orElseThrow(() -> new IllegalStateException(grower + " is neither a TreeGrower constant nor a sapling's")).getKey();
    }

    static Map<String, Object> moddedGrowers() throws ReflectiveOperationException {
        List<Object> known = new ArrayList<>();
        for (Field candidate : growerFields()) {
            known.add(candidate.get(null));
        }
        Map<String, Object> modded = new LinkedHashMap<>();
        for (Block block : BuiltInRegistries.BLOCK) {
            if (block instanceof SaplingBlock) {
                Object grower = field(block, SaplingBlock.class, "treeGrower");
                // WunderLib's FeatureSaplingBlock has no grower: it grows a feature of its own.
                if (grower != null && known.stream().noneMatch(other -> other == grower)) {
                    known.add(grower);
                    modded.put(BuiltInRegistries.BLOCK.getKey(block).toString(), grower);
                }
            }
        }
        return modded;
    }

    static String growers() throws ReflectiveOperationException {
        StringBuilder growers = new StringBuilder();
        List<TreeGrower> all = new ArrayList<>();
        for (Field growerField : growerFields()) {
            all.add((TreeGrower) growerField.get(null));
        }
        for (Object modded : moddedGrowers().values()) {
            all.add((TreeGrower) modded);
        }
        for (TreeGrower grower : all) {
            if (growers.length() > 0) {
                growers.append(',');
            }
            ResourceKey<?> shortest = (ResourceKey<?>) field(grower, TreeGrower.class, "shortestTreeType");
            growers.append('[').append(quote(growerName(grower)));
            growers.append(',').append(features(grower, "trees"));
            growers.append(',').append(features(grower, "megaTrees"));
            growers.append(',').append(features(grower, "flowerTrees"));
            growers.append(',').append(quote(shortest == null ? "" : shortest.identifier().toString())).append(']');
        }
        return growers.toString();
    }

    public static void main(String[] args) throws IOException, ReflectiveOperationException {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        Class<?>[] tick = {BlockState.class, ServerLevel.class, BlockPos.class, RandomSource.class};
        Class<?>[] precipitation = {BlockState.class, Level.class, BlockPos.class, Biome.Precipitation.class};
        Class<?>[] bonemeal = {ServerLevel.class, RandomSource.class, BlockPos.class, BlockState.class, BonemealSource.class};
        StringBuilder blocks = new StringBuilder();
        for (int id = 0; id < BuiltInRegistries.BLOCK.size(); id++) {
            Block block = BuiltInRegistries.BLOCK.byId(id);
            List<Integer> numbers = new ArrayList<>();
            double chance = 0.0;
            String name = "";
            if (block instanceof CropBlock crop) {
                for (int age = 0; age <= crop.getMaxAge(); age++) {
                    numbers.add(Block.BLOCK_STATE_REGISTRY.getId(crop.getStateForAge(age)));
                }
            } else if (block instanceof StemBlock) {
                numbers.add(blockId(field(block, StemBlock.class, "fruit")));
                numbers.add(blockId(field(block, StemBlock.class, "attachedStem")));
                name = ((TagKey<?>) field(block, StemBlock.class, "fruitSupportBlocks")).location().toString();
            } else if (block instanceof AttachedStemBlock) {
                numbers.add(blockId(field(block, AttachedStemBlock.class, "fruit")));
                numbers.add(blockId(field(block, AttachedStemBlock.class, "stem")));
            } else if (block instanceof GrowingPlantBlock plant) {
                Block head = (Block) invoke(plant, "getHeadBlock");
                numbers.add(BuiltInRegistries.BLOCK.getId(head));
                numbers.add(BuiltInRegistries.BLOCK.getId((Block) invoke(plant, "getBodyBlock")));
                numbers.add(head instanceof KelpBlock ? 1 : 0);
                numbers.add(head instanceof WeepingVinesBlock || head instanceof TwistingVinesBlock ? 1 : 0);
                chance = (double) field(head, GrowingPlantHeadBlock.class, "growPerTickProbability");
                name = ((Direction) field(block, GrowingPlantBlock.class, "growthDirection")).getSerializedName();
            } else if (block instanceof SpreadingSnowyBlock) {
                numbers.add(blockId(field(block, SpreadingSnowyBlock.class, "baseBlock")));
                if (block instanceof GrassBlock) {
                    name = VegetationPlacements.GRASS_BONEMEAL.identifier().toString();
                }
            } else if (block instanceof FarmlandBlock) {
                numbers.add(BuiltInRegistries.BLOCK.getId((Block) field(block, FarmlandBlock.class, "baseBlock")));
            } else if (block instanceof ChangeOverTimeBlock<?> ageing && ageing.getAge() instanceof WeatheringCopper.WeatherState age) {
                numbers.add(age.ordinal());
                // The block's own getNext, which a mod's copper overrides with its own table; vanilla's gives
                // WeatheringCopper.getNext(block).
                numbers.add(ageing.getNext(block.defaultBlockState()).map(next -> BuiltInRegistries.BLOCK.getId(next.getBlock())).orElse(-1));
                name = "weathering";
            } else if (block instanceof LayeredCauldronBlock) {
                name = ((Biome.Precipitation) field(block, LayeredCauldronBlock.class, "precipitationType")).getSerializedName();
            } else if (block instanceof SaplingBlock) {
                Object grower = field(block, SaplingBlock.class, "treeGrower");
                name = grower == null ? "" : growerName(grower);
            } else if (block instanceof CoralBlock || block instanceof CoralPlantBlock || block instanceof CoralFanBlock || block instanceof CoralWallFanBlock) {
                numbers.add(BuiltInRegistries.BLOCK.getId((Block) field(block, block.getClass(), "deadBlock")));
            } else if (block instanceof NyliumBlock) {
                name = NetherFeatures.NYLIUM_BONEMEAL.identifier().toString();
            } else if (block instanceof MushroomBlock) {
                name = ((ResourceKey<?>) field(block, MushroomBlock.class, "feature")).identifier().toString();
            } else if (block instanceof BonemealableFeaturePlacerBlock) {
                name = ((ResourceKey<?>) field(block, BonemealableFeaturePlacerBlock.class, "feature")).identifier().toString();
            } else if (block instanceof NetherFungusBlock) {
                numbers.add(BuiltInRegistries.BLOCK.getId((Block) field(block, NetherFungusBlock.class, "requiredBlock")));
                name = ((ResourceKey<?>) field(block, NetherFungusBlock.class, "feature")).identifier().toString();
            } else if (block instanceof SpeleothemBlock) {
                numbers.add(BuiltInRegistries.BLOCK.getId(((BlockState) field(block, SpeleothemBlock.class, "blockToGrowOn")).getBlock()));
                Method length = SpeleothemBlock.class.getDeclaredMethod("getMaxGrowthLength");
                length.setAccessible(true);
                numbers.add((Integer) length.invoke(block));
                Method landing = SpeleothemBlock.class.getDeclaredMethod("getStalactiteLandingSound");
                landing.setAccessible(true);
                numbers.add((Integer) landing.invoke(block));
                name = "speleothem";
            } else if (block instanceof IceBlock) {
                numbers.add(Block.BLOCK_STATE_REGISTRY.getId(((IceBlock) block).meltsInto()));
            } else {
                addModNumbers(block, numbers);
            }
            if (id > 0) {
                blocks.append(',');
            }
            blocks.append('[').append(quote(declaring(block.getClass(), "randomTick", tick)));
            blocks.append(',').append(quote(declaring(block.getClass(), "tick", tick)));
            blocks.append(',').append(quote(declaring(block.getClass(), "handlePrecipitation", precipitation)));
            blocks.append(',').append(numbers).append(',').append(Double.doubleToRawLongBits(chance));
            blocks.append(',').append(quote(name));
            blocks.append(',').append(quote(block instanceof BonemealableBlock ? declaring(block.getClass(), "performBonemeal", bonemeal) : ""));
            blocks.append(',').append(quote(block instanceof CropBlock ? declaring(block.getClass(), "getBonemealAgeIncrease", Level.class) : ""));
            blocks.append(',').append(grownFrom(block)).append(']');
        }
        StringBuilder states = new StringBuilder();
        for (int id = 0; id < Block.BLOCK_STATE_REGISTRY.size(); id++) {
            BlockState state = Block.BLOCK_STATE_REGISTRY.byId(id);
            if (id > 0) {
                states.append(',');
            }
            int flags = 0;
            if (state.isRandomlyTicking()) {
                flags |= BLOCK_TICKING;
            }
            if (state.getFluidState().isRandomlyTicking()) {
                flags |= FLUID_TICKING;
            }
            states.append(flags);
        }
        try (BufferedWriter out = Files.newBufferedWriter(Path.of(args[0]), StandardCharsets.UTF_8)) {
            out.write("{\"blocks\":[");
            out.write(blocks.toString());
            out.write("],\"states\":[");
            out.write(states.toString());
            out.write("],\"growers\":[");
            out.write(growers());
            out.write("]}");
        }
    }
}

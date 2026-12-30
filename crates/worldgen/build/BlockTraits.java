import java.io.BufferedWriter;
import java.io.IOException;
import java.lang.reflect.Field;
import java.lang.reflect.Modifier;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import net.minecraft.SharedConstants;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.server.Bootstrap;
import net.minecraft.tags.TagKey;
import net.minecraft.world.level.BlockGetter;
import net.minecraft.world.level.EmptyBlockGetter;
import net.minecraft.world.level.LevelReader;
import net.minecraft.world.level.ScheduledTickAccess;
import net.minecraft.util.RandomSource;
import java.util.ArrayList;
import java.util.List;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.DoublePlantBlock;
import net.minecraft.world.level.block.SupportType;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.material.FlowingFluid;
import net.minecraft.world.level.material.FluidState;

public class BlockTraits {
    static final int SOLID = 1;
    static final int REPLACEABLE = 2;
    static final int SOURCE = 4;
    static final int LIQUID = 8;
    static final int PLANT = 1 << 6;
    static final int OCCLUDES = 1 << 12;
    static final int CENTER = 1 << 18;
    static final int COLLISION_TOP = 1 << 24;
    static final int COLLISION_FULL = 1 << 25;
    static final int FLAMMABLE = 1 << 31;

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

    static String declaringClass(Class<?> type, String name, Class<?>... parameters) {
        for (Class<?> current = type; current != null; current = current.getSuperclass()) {
            try {
                current.getDeclaredMethod(name, parameters);
                return ruleName(current);
            } catch (NoSuchMethodException missing) {
            }
        }
        return "-";
    }

    static String shapeChain(Class<?> type) {
        List<String> chain = new ArrayList<>();
        for (Class<?> current = type; current != null && current != Block.class; current = current.getSuperclass()) {
            try {
                current.getDeclaredMethod("updateShape", BlockState.class, LevelReader.class, ScheduledTickAccess.class, BlockPos.class,
                    Direction.class, BlockPos.class, BlockState.class, RandomSource.class);
                chain.add(ruleName(current));
            } catch (NoSuchMethodException missing) {
            }
        }
        return chain.isEmpty() ? "-" : String.join(",", chain);
    }

    /** The one tag a plant asks its ground for, or the blocks a WunderLib crop lists as its {@code terrain}. */
    static String supportTag(Block block) throws ReflectiveOperationException {
        for (Class<?> current = block.getClass(); current != null; current = current.getSuperclass()) {
            for (Field field : current.getDeclaredFields()) {
                if (current.getSimpleName().equals("PottableCropBlock") && field.getName().equals("terrain")) {
                    field.setAccessible(true);
                    List<String> terrain = new ArrayList<>();
                    for (Object key : (List<?>) field.get(block)) {
                        terrain.add(BuiltInRegistries.BLOCK.getKey((Block) key.getClass().getMethod("block").invoke(key)).toString());
                    }
                    return terrain.isEmpty() ? "-" : String.join(",", terrain);
                }
                if (field.getType() == TagKey.class && !Modifier.isStatic(field.getModifiers())) {
                    field.setAccessible(true);
                    return ((TagKey<?>) field.get(block)).location().toString();
                }
            }
        }
        return "-";
    }

    /** The blocks' WunderLib traits ({@code BlockTrait}), which Better End's blocks carry their rules in. */
    static void writeModTraits(BufferedWriter out) throws Exception {
        ClassLoader loader = BlockTraits.class.getClassLoader();
        if (loader.getResource("wunderlib.fabric.mixins.json") == null) {
            return;
        }
        Class<?> traits = loader.loadClass("de.ambertation.wunderlib.block.api.classify.Traits");
        var ops = net.minecraft.resources.RegistryOps.create(com.mojang.serialization.JsonOps.INSTANCE,
            net.minecraft.core.RegistryAccess.fromRegistryOfRegistries(BuiltInRegistries.REGISTRY));
        for (Object type : (java.util.Collection<?>) traits.getMethod("all").invoke(null)) {
            Object id = type.getClass().getField("id").get(type);
            java.util.Optional<?> codec = (java.util.Optional<?>) type.getClass().getField("codec").get(type);
            for (Block block : BuiltInRegistries.BLOCK) {
                java.util.Optional<?> trait = (java.util.Optional<?>) type.getClass().getMethod("get", Block.class).invoke(type, block);
                if (trait.isEmpty()) {
                    continue;
                }
                @SuppressWarnings("unchecked")
                com.mojang.serialization.MapCodec<Object> of = (com.mojang.serialization.MapCodec<Object>) codec.orElseThrow();
                out.write("trait " + BuiltInRegistries.BLOCK.getKey(block) + " " + id + " " + of.codec().encodeStart(ops, trait.get()).getOrThrow() + "\n");
            }
        }
    }

    /** The part of BCLib's {@code BlocksHelper.replaceableOrPlant} that no tag and no {@code canBeReplaced} decides. */
    static java.util.function.Predicate<BlockState> plants() throws ReflectiveOperationException {
        ClassLoader loader = BlockTraits.class.getClassLoader();
        if (loader.getResource("org/betterx/bclib/util/BlocksHelper.class") == null) {
            return state -> false;
        }
        String classify = "de.ambertation.wunderlib.block.api.classify.";
        java.lang.reflect.Method classification = loader.loadClass(classify + "Classifications").getMethod("of", Block.class);
        java.lang.reflect.Method has = loader.loadClass(classify + "RuntimeClassification").getMethod("has", loader.loadClass(classify + "Flag"));
        Object plantLike = loader.loadClass("de.ambertation.wunderlib.block.api.classify.Flags").getField("PLANT_LIKE").get(null);
        var sounds = java.util.Set.of(
            net.minecraft.world.level.block.sounds.BlockSoundSets.GRASS, net.minecraft.world.level.block.sounds.BlockSoundSets.WET_GRASS,
            net.minecraft.world.level.block.sounds.BlockSoundSets.CROP, net.minecraft.world.level.block.sounds.BlockSoundSets.CAVE_VINES);
        return state -> {
            Block block = state.getBlock();
            try {
                java.util.Optional<?> classified = (java.util.Optional<?>) classification.invoke(null, block);
                if (classified.isPresent() && (boolean) has.invoke(classified.get(), plantLike)) {
                    return true;
                }
            } catch (ReflectiveOperationException error) {
                throw new IllegalStateException(error);
            }
            boolean popped = state.getPistonPushReaction() == net.minecraft.world.level.material.PushReaction.POPPED;
            return popped && block.defaultDestroyTime() == 0.0F || state.getSounds().filter(sounds::contains).isPresent();
        };
    }

    public static void main(String[] args) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        try (BufferedWriter out = Files.newBufferedWriter(Path.of(args[0]), StandardCharsets.UTF_8)) {
            java.lang.reflect.Field igniteField = net.minecraft.world.level.block.FireBlock.class.getDeclaredField("igniteOdds");
            java.lang.reflect.Field burnField = net.minecraft.world.level.block.FireBlock.class.getDeclaredField("burnOdds");
            igniteField.setAccessible(true);
            burnField.setAccessible(true);
            it.unimi.dsi.fastutil.objects.Object2IntMap<?> ignites = (it.unimi.dsi.fastutil.objects.Object2IntMap<?>) igniteField.get(net.minecraft.world.level.block.Blocks.FIRE);
            it.unimi.dsi.fastutil.objects.Object2IntMap<?> burns = (it.unimi.dsi.fastutil.objects.Object2IntMap<?>) burnField.get(net.minecraft.world.level.block.Blocks.FIRE);
            for (Block block : BuiltInRegistries.BLOCK) {
                out.write("fire " + ignites.getInt(block) + " " + burns.getInt(block) + " " + (block.defaultBlockState().ignitedByLava() ? 1 : 0) + "\n");
            }
            writeModTraits(out);
            for (Block block : BuiltInRegistries.BLOCK) {
                String survive = declaringClass(block.getClass(), "canSurvive", BlockState.class, LevelReader.class, BlockPos.class);
                String placeOn = declaringClass(block.getClass(), "mayPlaceOn", BlockState.class, BlockGetter.class, BlockPos.class);
                String doublePlant = block instanceof DoublePlantBlock ? "1" : "0";
                out.write("block " + BuiltInRegistries.BLOCK.getKey(block) + " " + survive + " " + placeOn + " " + supportTag(block) + " " + doublePlant + " " + shapeChain(block.getClass()) + "\n");
            }
            java.lang.reflect.Method igniteOdds = net.minecraft.world.level.block.FireBlock.class.getDeclaredMethod("getIgniteOdds", BlockState.class);
            igniteOdds.setAccessible(true);
            java.util.function.Predicate<BlockState> plants = plants();
            for (int id = 0; id < Block.BLOCK_STATE_REGISTRY.size(); id++) {
                BlockState state = Block.BLOCK_STATE_REGISTRY.byId(id);
                FluidState fluid = state.getFluidState();
                int flags = (state.isSolid() ? SOLID : 0) | (state.canBeReplaced() ? REPLACEABLE : 0) | (state.liquid() ? LIQUID : 0);
                for (Direction direction : Direction.values()) {
                    if (Block.isShapeFullBlock(state.getFaceOcclusionShape(direction))) {
                        flags |= OCCLUDES << direction.ordinal();
                    }
                }
                for (Direction direction : Direction.values()) {
                    if (state.isFaceSturdy(EmptyBlockGetter.INSTANCE, BlockPos.ZERO, direction, SupportType.CENTER)) {
                        flags |= CENTER << direction.ordinal();
                    }
                }
                for (Direction direction : Direction.values()) {
                    if (Block.isFaceFull(state.getCollisionShape(EmptyBlockGetter.INSTANCE, BlockPos.ZERO), direction)) {
                        flags |= COLLISION_FULL << direction.ordinal();
                    }
                }
                if (!state.getCollisionShape(EmptyBlockGetter.INSTANCE, BlockPos.ZERO).getFaceShape(Direction.UP).isEmpty()) {
                    flags |= COLLISION_TOP;
                }
                if ((int) igniteOdds.invoke(net.minecraft.world.level.block.Blocks.FIRE, state) > 0) {
                    flags |= FLAMMABLE;
                }
                if (plants.test(state)) {
                    flags |= PLANT;
                }
                if (!fluid.isEmpty() && fluid.isSource()) {
                    flags |= SOURCE;
                }
                out.write("state " + Integer.toUnsignedString(flags) + " " + BuiltInRegistries.FLUID.getId(fluid.getType()) + " " + fluid.getAmount() + "\n");
            }
        }
    }
}

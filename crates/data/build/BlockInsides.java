import java.io.BufferedWriter;
import java.io.IOException;
import java.lang.reflect.Field;
import java.lang.reflect.Method;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import net.minecraft.SharedConstants;
import net.minecraft.core.BlockPos;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.InsideBlockEffectApplier;
import net.minecraft.world.level.BlockGetter;
import net.minecraft.world.level.EmptyBlockGetter;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.block.BaseFireBlock;
import net.minecraft.world.level.block.BasePressurePlateBlock;
import net.minecraft.world.level.block.WeightedPressurePlateBlock;
import net.minecraft.world.level.block.state.properties.BlockSetType;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.CampfireBlock;
import net.minecraft.world.level.block.state.BlockBehaviour;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.phys.AABB;

public class BlockInsides {
    static final Class<?>[] INSIDE = {BlockState.class, Level.class, BlockPos.class, Entity.class, InsideBlockEffectApplier.class, boolean.class};
    static final Class<?>[] STEP = {Level.class, BlockPos.class, BlockState.class, Entity.class};
    static final Class<?>[] SHAPE = {BlockState.class, BlockGetter.class, BlockPos.class, Entity.class};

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

    static String declaring(Class<?> type, String name, Class<?>[] parameters) {
        for (Class<?> current = type; current != null; current = current.getSuperclass()) {
            try {
                current.getDeclaredMethod(name, parameters);
                return ruleName(current);
            } catch (NoSuchMethodException missing) {
            }
        }
        throw new IllegalStateException(type + " has no " + name);
    }

    static float fireDamage(Block block) throws ReflectiveOperationException {
        if (block instanceof BaseFireBlock) {
            Field field = BaseFireBlock.class.getDeclaredField("fireDamage");
            field.setAccessible(true);
            return field.getFloat(block);
        }
        if (block instanceof CampfireBlock) {
            Field field = CampfireBlock.class.getDeclaredField("fireDamage");
            field.setAccessible(true);
            return field.getInt(block);
        }
        return 0.0F;
    }

    static String plate(Block block) throws ReflectiveOperationException {
        if (!(block instanceof BasePressurePlateBlock)) {
            return "[\"none\",0,-1,-1,0]";
        }
        Method pressed = BasePressurePlateBlock.class.getDeclaredMethod("getPressedTime");
        pressed.setAccessible(true);
        Field typeField = BasePressurePlateBlock.class.getDeclaredField("type");
        typeField.setAccessible(true);
        BlockSetType type = (BlockSetType) typeField.get(block);
        String kind = type.pressurePlateSensitivity().name().toLowerCase();
        int weight = 0;
        if (block instanceof WeightedPressurePlateBlock) {
            Field max = WeightedPressurePlateBlock.class.getDeclaredField("maxWeight");
            max.setAccessible(true);
            weight = max.getInt(block);
            kind = "weighted";
        }
        return "[\"" + kind + "\"," + pressed.invoke(block) + "," + BuiltInRegistries.SOUND_EVENT.getId(type.pressurePlateClickOn())
            + "," + BuiltInRegistries.SOUND_EVENT.getId(type.pressurePlateClickOff()) + "," + weight + "]";
    }

    static String hex(double value) {
        return Long.toString(Double.doubleToRawLongBits(value));
    }

    public static void main(String[] args) throws IOException, ReflectiveOperationException {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        Method insideShape = BlockBehaviour.class.getDeclaredMethod("getEntityInsideCollisionShape", SHAPE);
        insideShape.setAccessible(true);
        StringBuilder blocks = new StringBuilder();
        StringBuilder shapes = new StringBuilder();
        for (int id = 0; id < BuiltInRegistries.BLOCK.size(); id++) {
            Block block = BuiltInRegistries.BLOCK.byId(id);
            String shapeClass = declaring(block.getClass(), "getEntityInsideCollisionShape", SHAPE);
            if (id > 0) {
                blocks.append(',');
            }
            blocks.append("[\"").append(declaring(block.getClass(), "entityInside", INSIDE)).append('"');
            blocks.append(",\"").append(declaring(block.getClass(), "stepOn", STEP)).append('"');
            blocks.append(",\"").append(shapeClass).append('"');
            blocks.append(',').append(Float.floatToRawIntBits(fireDamage(block)));
            blocks.append(',').append(plate(block)).append(']');
            if (!shapeClass.equals("LavaCauldronBlock") && !shapeClass.equals("LayeredCauldronBlock")) {
                continue;
            }
            for (BlockState state : block.getStateDefinition().getPossibleStates()) {
                Object shape = insideShape.invoke(block, state, EmptyBlockGetter.INSTANCE, BlockPos.ZERO, null);
                if (shapes.length() > 0) {
                    shapes.append(',');
                }
                shapes.append('[').append(Block.BLOCK_STATE_REGISTRY.getId(state)).append(",[");
                boolean first = true;
                for (AABB box : ((net.minecraft.world.phys.shapes.VoxelShape) shape).toAabbs()) {
                    if (!first) {
                        shapes.append(',');
                    }
                    first = false;
                    shapes.append('[').append(hex(box.minX)).append(',').append(hex(box.minY)).append(',').append(hex(box.minZ));
                    shapes.append(',').append(hex(box.maxX)).append(',').append(hex(box.maxY)).append(',').append(hex(box.maxZ)).append(']');
                }
                shapes.append("]]");
            }
        }
        try (BufferedWriter out = Files.newBufferedWriter(Path.of(args[0]), StandardCharsets.UTF_8)) {
            out.write("{\"blocks\":[");
            out.write(blocks.toString());
            out.write("],\"shapes\":[");
            out.write(shapes.toString());
            out.write("]}");
        }
    }
}

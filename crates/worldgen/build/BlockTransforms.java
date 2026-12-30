import java.io.BufferedOutputStream;
import java.io.DataOutputStream;
import java.io.BufferedWriter;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.world.level.block.FallingBlock;
import net.minecraft.SharedConstants;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Mirror;
import net.minecraft.world.level.block.Rotation;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.block.EntityBlock;
import net.minecraft.world.level.block.LiquidBlockContainer;
import net.minecraft.world.level.block.entity.BlockEntity;
import net.minecraft.world.level.LevelAccessor;
import net.minecraft.world.level.material.FluidState;
import net.minecraft.world.RandomizableContainer;
import net.minecraft.core.BlockPos;
import java.util.Set;
import java.util.TreeSet;

public class BlockTransforms {
    static String liquidKind(Block block) throws Exception {
        Class<?> declaring = block.getClass()
            .getMethod("placeLiquid", LevelAccessor.class, BlockPos.class, BlockState.class, FluidState.class)
            .getDeclaringClass();
        return switch (declaring.getSimpleName()) {
            case "SimpleWaterloggedBlock", "DriedGhastBlock" -> "waterlogged";
            case "SlabBlock" -> "slab";
            case "CampfireBlock", "CandleBlock" -> "unlit";
            case "KelpBlock", "KelpPlantBlock", "SeagrassBlock", "TallSeagrassBlock" -> "inert";
            // Better End and its libraries.
            case "EndLanternBlock", "EndUnderwaterWallPlantBlock", "HydrothermalVentBlock", "StalactiteBlock", "UnderwaterPlantBlock",
                "VentBubbleColumnBlock" -> "inert";
            case "SulphurCrystalBlock", "SmaragdantCrystalShardBlock" -> "swallowed";
            case "FluidLoggedClusterBlock", "TallClusterBlock" -> {
                java.lang.reflect.Field field = declaring.getDeclaredField("fluid");
                field.setAccessible(true);
                Object fluid = field.get(block);
                Object kind = fluid.getClass().getMethod("fluid").invoke(fluid);
                if (kind != net.minecraft.world.level.material.Fluids.WATER) {
                    throw new IllegalStateException(block + " is logged with " + kind + ", which isn't ported");
                }
                yield "waterlogged";
            }
            default -> throw new IllegalStateException(block + " fills with liquid through " + declaring + ", which isn't ported");
        };
    }

    public static void main(String[] args) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        try (DataOutputStream out = new DataOutputStream(new BufferedOutputStream(Files.newOutputStream(Path.of(args[0]))))) {
            for (int id = 0; id < Block.BLOCK_STATE_REGISTRY.size(); id++) {
                BlockState state = Block.BLOCK_STATE_REGISTRY.byId(id);
                BlockState[] transformed = {
                    state.rotate(Rotation.CLOCKWISE_90),
                    state.rotate(Rotation.CLOCKWISE_180),
                    state.rotate(Rotation.COUNTERCLOCKWISE_90),
                    state.mirror(Mirror.LEFT_RIGHT),
                    state.mirror(Mirror.FRONT_BACK),
                };
                for (BlockState each : transformed) {
                    int value = Block.BLOCK_STATE_REGISTRY.getId(each);
                    out.writeByte(value & 0xFF);
                    out.writeByte(value >> 8);
                }
            }
        }
        try (DataOutputStream out = new DataOutputStream(new BufferedOutputStream(Files.newOutputStream(Path.of(args[2]))))) {
            for (int id = 0; id < Block.BLOCK_STATE_REGISTRY.size(); id++) {
                BlockState state = Block.BLOCK_STATE_REGISTRY.byId(id);
                int bits = Block.isShapeFullBlock(state.getShape(net.minecraft.world.level.EmptyBlockGetter.INSTANCE, BlockPos.ZERO)) ? 1 : 0;
                var collision = state.getCollisionShape(net.minecraft.world.level.EmptyBlockGetter.INSTANCE, BlockPos.ZERO);
                for (net.minecraft.core.Direction direction : net.minecraft.core.Direction.values()) {
                    if (Block.isFaceFull(collision, direction)) {
                        bits |= 2 << direction.ordinal();
                    }
                }
                out.writeByte(bits);
            }
        }
        try (BufferedWriter out = Files.newBufferedWriter(Path.of(args[1]), StandardCharsets.UTF_8)) {
            Set<String> randomizable = new TreeSet<>();
            for (Block block : BuiltInRegistries.BLOCK) {
                String name = BuiltInRegistries.BLOCK.getKey(block).toString();
                if (block instanceof FallingBlock) {
                    out.write("falling " + name + "\n");
                }
                if (block instanceof LiquidBlockContainer) {
                    out.write("liquid " + name + " " + liquidKind(block) + "\n");
                }
                if (block instanceof EntityBlock entityBlock && !name.equals("minecraft:vault")) {
                    BlockEntity entity = entityBlock.newBlockEntity(BlockPos.ZERO, block.defaultBlockState());
                    if (entity instanceof RandomizableContainer) {
                        randomizable.add(BuiltInRegistries.BLOCK_ENTITY_TYPE.getKey(entity.getType()).toString());
                    }
                }
            }
            for (String name : randomizable) {
                out.write("randomizable " + name + "\n");
            }
        }
    }
}

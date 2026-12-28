import java.io.BufferedWriter;
import java.io.IOException;
import java.lang.reflect.Field;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import net.minecraft.SharedConstants;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.server.Bootstrap;
import net.minecraft.sounds.SoundEvent;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.ButtonBlock;
import net.minecraft.world.level.block.NoteBlock;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.block.state.properties.BlockSetType;
import net.minecraft.world.level.block.state.properties.NoteBlockInstrument;

public class RedstoneBlocks {
    static final int DEPENDS_ON_LEVEL = -1;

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

    static int sound(SoundEvent event) {
        return BuiltInRegistries.SOUND_EVENT.getId(event);
    }

    static int analogOutput(BlockState state) {
        if (!state.hasAnalogOutputSignal()) {
            return 0;
        }
        try {
            return state.getAnalogOutputSignal(null, BlockPos.ZERO, Direction.NORTH);
        } catch (RuntimeException needsLevel) {
            return DEPENDS_ON_LEVEL;
        }
    }

    public static void main(String[] args) throws IOException, ReflectiveOperationException {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        StringBuilder blocks = new StringBuilder();
        for (int id = 0; id < BuiltInRegistries.BLOCK.size(); id++) {
            Block block = BuiltInRegistries.BLOCK.byId(id);
            if (id > 0) {
                blocks.append(',');
            }
            blocks.append("[[");
            for (Class<?> current = block.getClass(); current != Block.class; current = current.getSuperclass()) {
                if (current != block.getClass()) {
                    blocks.append(',');
                }
                blocks.append('"').append(ruleName(current)).append('"');
            }
            blocks.append(']');
            int pressedTicks = 0;
            int clickOn = -1;
            int clickOff = -1;
            boolean arrows = false;
            if (block instanceof ButtonBlock) {
                BlockSetType type = (BlockSetType) field(block, ButtonBlock.class, "type");
                pressedTicks = (int) field(block, ButtonBlock.class, "ticksToStayPressed");
                clickOn = sound(type.buttonClickOn());
                clickOff = sound(type.buttonClickOff());
                arrows = type.canButtonBeActivatedByArrows();
            }
            blocks.append(',').append(pressedTicks).append(',').append(clickOn).append(',').append(clickOff).append(',').append(arrows);
            blocks.append(',').append(block.defaultBlockState().instrument().ordinal());
            blocks.append(",\"").append(block.defaultBlockState().getPistonPushReaction().name()).append('"');
            blocks.append(']');
        }
        StringBuilder states = new StringBuilder();
        for (int id = 0; id < Block.BLOCK_STATE_REGISTRY.size(); id++) {
            BlockState state = Block.BLOCK_STATE_REGISTRY.byId(id);
            if (id > 0) {
                states.append(',');
            }
            states.append('[').append(state.isSignalSource()).append(',').append(analogOutput(state)).append(']');
        }
        StringBuilder instruments = new StringBuilder();
        for (NoteBlockInstrument instrument : NoteBlockInstrument.values()) {
            if (instrument.ordinal() > 0) {
                instruments.append(',');
            }
            int event = instrument.hasCustomSound() ? -1 : sound(instrument.getSoundEvent().value());
            instruments.append("[\"").append(instrument.getSerializedName()).append("\",").append(instrument.isTunable()).append(',').append(instrument.hasCustomSound())
                .append(',').append(instrument.worksAboveNoteBlock()).append(',').append(event).append(']');
        }
        StringBuilder pitches = new StringBuilder();
        for (int note = 0; note <= 24; note++) {
            if (note > 0) {
                pitches.append(',');
            }
            pitches.append(Float.floatToRawIntBits(NoteBlock.getPitchFromNote(note)));
        }
        try (BufferedWriter out = Files.newBufferedWriter(Path.of(args[0]), StandardCharsets.UTF_8)) {
            out.write("{\"blocks\":[");
            out.write(blocks.toString());
            out.write("],\"states\":[");
            out.write(states.toString());
            out.write("],\"instruments\":[");
            out.write(instruments.toString());
            out.write("],\"pitches\":[");
            out.write(pitches.toString());
            out.write("]}");
        }
    }
}

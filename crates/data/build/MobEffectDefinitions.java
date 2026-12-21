import com.google.gson.JsonArray;
import com.google.gson.JsonObject;
import java.lang.reflect.Field;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.Optional;
import net.minecraft.SharedConstants;
import net.minecraft.core.Holder;
import net.minecraft.core.particles.ColorParticleOption;
import net.minecraft.core.particles.ParticleOptions;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.server.Bootstrap;
import net.minecraft.sounds.SoundEvent;
import net.minecraft.world.effect.MobEffect;
import net.minecraft.world.effect.MobEffectInstance;
import net.minecraft.world.item.Item;
import net.minecraft.world.item.alchemy.Potion;
import net.minecraft.world.item.component.SuspiciousStewEffects;
import net.minecraft.world.level.block.SuspiciousEffectHolder;

public class MobEffectDefinitions {
    static String bits(double value) {
        return Long.toString(Double.doubleToRawLongBits(value));
    }

    static Object field(Object owner, Class<?> declaring, String name) throws Exception {
        Field field = declaring.getDeclaredField(name);
        field.setAccessible(true);
        return field.get(owner);
    }

    static int particleColor(ParticleOptions options) throws Exception {
        return options instanceof ColorParticleOption color ? (int) field(color, ColorParticleOption.class, "color") : 0;
    }

    /** What a mod's effect could change of its vanilla class's behaviour by overriding it. */
    private static final java.util.Set<String> BEHAVIOR = java.util.Set.of(
        "applyEffectTick", "applyInstantaneousEffect", "shouldApplyEffectTickThisTick", "onEffectStarted", "onEffectAdded",
        "onMobRemoved", "onMobHurt", "isInstantaneous", "createModifiers", "removeAttributeModifiers", "addAttributeModifiers",
        "createParticleOptions", "getBlendInDurationTicks", "getBlendOutDurationTicks", "getBlendOutAdvanceTicks");

    /** The nearest vanilla class: a mod's effect behaves as the vanilla class it extends, unless it overrides it. */
    private static Class<?> vanillaClass(Class<?> type) {
        while (!type.getName().startsWith("net.minecraft.")) {
            type = type.getSuperclass();
        }
        return type;
    }

    /** The behaviour methods a mod's classes override, which the build refuses until a port covers them. */
    private static JsonArray overrides(Class<?> type) {
        JsonArray names = new JsonArray();
        for (Class<?> at = type; !at.getName().startsWith("net.minecraft."); at = at.getSuperclass()) {
            for (java.lang.reflect.Method method : at.getDeclaredMethods()) {
                if (BEHAVIOR.contains(method.getName()) && !names.contains(new com.google.gson.JsonPrimitive(method.getName()))) {
                    names.add(method.getName());
                }
            }
        }
        return names;
    }

    public static void main(String[] args) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        JsonArray effects = new JsonArray();
        for (int id = 0; id < BuiltInRegistries.MOB_EFFECT.size(); id++) {
            MobEffect effect = BuiltInRegistries.MOB_EFFECT.byId(id);
            Holder<MobEffect> holder = BuiltInRegistries.MOB_EFFECT.wrapAsHolder(effect);
            JsonObject entry = new JsonObject();
            entry.addProperty("id", holder.getRegisteredName());
            Class<?> vanilla = vanillaClass(effect.getClass());
            entry.addProperty("class", vanilla.getSimpleName());
            JsonArray overridden = overrides(effect.getClass());
            if (!overridden.isEmpty()) {
                entry.add("overrides", overridden);
            }
            if (vanilla.getSimpleName().equals("HealOrHarmMobEffect")) {
                entry.addProperty("harm", (boolean) field(effect, vanilla, "isHarm"));
            }
            entry.addProperty("instantaneous", effect.isInstantaneous());
            Optional<?> sound = (Optional<?>) field(effect, MobEffect.class, "soundOnAdded");
            sound.ifPresent(event -> entry.addProperty("sound", ((SoundEvent) event).location().toString()));
            ParticleOptions plain = effect.createParticleOptions(new MobEffectInstance(holder, 1, 0, false, true));
            ParticleOptions ambient = effect.createParticleOptions(new MobEffectInstance(holder, 1, 0, true, true));
            entry.addProperty("particle", BuiltInRegistries.PARTICLE_TYPE.getId(plain.getType()));
            entry.addProperty("colored", plain instanceof ColorParticleOption);
            entry.addProperty("plain_color", particleColor(plain));
            entry.addProperty("ambient_color", particleColor(ambient));
            JsonArray modifiers = new JsonArray();
            effect.createModifiers(0, (attribute, modifier) -> {
                JsonObject entryModifier = new JsonObject();
                entryModifier.addProperty("attribute", attribute.getRegisteredName());
                entryModifier.addProperty("id", modifier.id().toString());
                entryModifier.addProperty("amount", bits(modifier.amount()));
                entryModifier.addProperty("operation", modifier.operation().ordinal());
                modifiers.add(entryModifier);
            });
            entry.add("modifiers", modifiers);
            effects.add(entry);
        }
        Files.writeString(Path.of(args[0]), effects.toString());
        JsonArray potions = new JsonArray();
        for (int id = 0; id < BuiltInRegistries.POTION.size(); id++) {
            Potion potion = BuiltInRegistries.POTION.byId(id);
            JsonArray instances = new JsonArray();
            for (MobEffectInstance instance : potion.getEffects()) {
                JsonArray fields = new JsonArray();
                fields.add(BuiltInRegistries.MOB_EFFECT.getId(instance.getEffect().value()));
                fields.add(instance.getDuration());
                fields.add(instance.getAmplifier());
                fields.add(instance.isAmbient());
                fields.add(instance.isVisible());
                fields.add(instance.showIcon());
                instances.add(fields);
            }
            JsonObject entry = new JsonObject();
            entry.addProperty("name", potion.name());
            entry.add("effects", instances);
            potions.add(entry);
        }
        Files.writeString(Path.of(args[1]), potions.toString());
        JsonArray holders = new JsonArray();
        for (int id = 0; id < BuiltInRegistries.ITEM.size(); id++) {
            Item item = BuiltInRegistries.ITEM.byId(id);
            SuspiciousEffectHolder holder = SuspiciousEffectHolder.tryGet(item);
            if (holder == null) {
                continue;
            }
            JsonArray entries = new JsonArray();
            for (SuspiciousStewEffects.Entry entry : holder.getSuspiciousEffects().effects()) {
                JsonArray fields = new JsonArray();
                fields.add(BuiltInRegistries.MOB_EFFECT.getId(entry.effect().value()));
                fields.add(entry.duration());
                entries.add(fields);
            }
            JsonArray pair = new JsonArray();
            pair.add(id);
            pair.add(entries);
            holders.add(pair);
        }
        Files.writeString(Path.of(args[2]), holders.toString());
    }
}

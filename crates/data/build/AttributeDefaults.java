import com.google.gson.JsonArray;
import com.google.gson.JsonObject;
import java.nio.file.Files;
import java.nio.file.Path;
import net.minecraft.SharedConstants;
import net.minecraft.core.Holder;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.entity.ai.attributes.Attribute;
import net.minecraft.world.entity.ai.attributes.AttributeSupplier;
import net.minecraft.world.entity.ai.attributes.RangedAttribute;
import net.minecraft.world.entity.EntityType;
import net.minecraft.world.entity.LivingEntity;
import net.minecraft.world.entity.ai.attributes.DefaultAttributes;

public class AttributeDefaults {
    static String bits(double value) {
        return Long.toString(Double.doubleToRawLongBits(value));
    }

    @SuppressWarnings("unchecked")
    public static void main(String[] args) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        JsonArray attributes = new JsonArray();
        for (int id = 0; id < BuiltInRegistries.ATTRIBUTE.size(); id++) {
            Attribute attribute = BuiltInRegistries.ATTRIBUTE.byId(id);
            Holder<Attribute> holder = BuiltInRegistries.ATTRIBUTE.wrapAsHolder(attribute);
            // A mod's attribute without a range keeps any value; every vanilla one has a range.
            RangedAttribute ranged = attribute instanceof RangedAttribute range ? range : null;
            if (ranged == null && attribute.getClass().getMethod("sanitizeValue", double.class).getDeclaringClass() != Attribute.class) {
                throw new IllegalStateException(holder.getRegisteredName() + " sanitizes its values in a way that isn't ported");
            }
            JsonObject entry = new JsonObject();
            entry.addProperty("id", holder.getRegisteredName());
            entry.addProperty("description", attribute.getDescriptionId());
            entry.addProperty("default", bits(attribute.getDefaultValue()));
            entry.addProperty("min", bits(ranged == null ? Double.NEGATIVE_INFINITY : ranged.getMinValue()));
            entry.addProperty("max", bits(ranged == null ? Double.POSITIVE_INFINITY : ranged.getMaxValue()));
            entry.addProperty("syncable", attribute.isClientSyncable());
            attributes.add(entry);
        }
        JsonArray suppliers = new JsonArray();
        for (int id = 0; id < BuiltInRegistries.ENTITY_TYPE.size(); id++) {
            EntityType<?> type = BuiltInRegistries.ENTITY_TYPE.byId(id);
            JsonArray bases = new JsonArray();
            if (DefaultAttributes.hasSupplier(type)) {
                AttributeSupplier supplier = DefaultAttributes.getSupplier((EntityType<? extends LivingEntity>) type);
                for (int attribute = 0; attribute < BuiltInRegistries.ATTRIBUTE.size(); attribute++) {
                    Holder<Attribute> holder = BuiltInRegistries.ATTRIBUTE.wrapAsHolder(BuiltInRegistries.ATTRIBUTE.byId(attribute));
                    bases.add(supplier.hasAttribute(holder) ? bits(supplier.getBaseValue(holder)) : null);
                }
            }
            suppliers.add(bases);
        }
        JsonObject output = new JsonObject();
        output.add("attributes", attributes);
        output.add("suppliers", suppliers);
        Files.writeString(Path.of(args[0]), output.toString());
    }
}

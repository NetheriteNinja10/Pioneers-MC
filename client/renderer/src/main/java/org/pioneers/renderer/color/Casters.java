package org.pioneers.renderer.color;

import net.minecraft.client.Camera;
import net.minecraft.client.multiplayer.ClientLevel;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.item.ItemEntity;
import net.minecraft.world.phys.AABB;
import net.minecraft.world.phys.Vec3;

/** The nearby entities that cast sun shadows, as boxes relative to the camera for the shader to test rays against. */
final class Casters {
    static final int MAX = 32;
    /** Per caster two vec4: the box's minimum corner and its maximum corner. */
    static final float[] BOXES = new float[MAX * 8];
    static int count;

    private Casters() {
    }

    static void update(ClientLevel level, Camera camera, float partialTick, double maxDistance, boolean enabled) {
        count = 0;
        if (!enabled) return;
        Vec3 eye = camera.getPosition();
        double limit = maxDistance * maxDistance;
        // keep the nearest MAX when more are around
        double[] distances = new double[MAX];
        for (Entity entity : level.entitiesForRendering()) {
            if (entity.isInvisible() || entity instanceof ItemEntity) continue;
            if (entity == camera.getEntity() && !camera.isDetached()) continue;
            AABB box = entity.getBoundingBox();
            if (box.getXsize() > 8 || box.getYsize() > 8) continue;
            Vec3 shift = entity.getPosition(partialTick).subtract(entity.position());
            double dx = box.getCenter().x + shift.x - eye.x, dy = box.getCenter().y + shift.y - eye.y,
                    dz = box.getCenter().z + shift.z - eye.z;
            double distance = dx * dx + dy * dy + dz * dz;
            if (distance > limit) continue;
            int slot = count;
            if (count < MAX) {
                count++;
            } else {
                slot = 0;
                for (int i = 1; i < MAX; i++) if (distances[i] > distances[slot]) slot = i;
                if (distances[slot] <= distance) continue;
            }
            distances[slot] = distance;
            int at = slot * 8;
            BOXES[at] = (float) (box.minX + shift.x - eye.x);
            BOXES[at + 1] = (float) (box.minY + shift.y - eye.y);
            BOXES[at + 2] = (float) (box.minZ + shift.z - eye.z);
            BOXES[at + 3] = 0;
            BOXES[at + 4] = (float) (box.maxX + shift.x - eye.x);
            BOXES[at + 5] = (float) (box.maxY + shift.y - eye.y);
            BOXES[at + 6] = (float) (box.maxZ + shift.z - eye.z);
            BOXES[at + 7] = 0;
        }
    }
}

package org.pioneers.renderer.color;

import it.unimi.dsi.fastutil.ints.IntOpenHashSet;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Comparator;
import java.util.List;
import java.util.concurrent.SynchronousQueue;
import java.util.concurrent.atomic.AtomicReference;
import java.util.function.LongFunction;
import net.minecraft.client.multiplayer.ClientLevel;
import net.minecraft.core.SectionPos;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.LivingEntity;
import net.minecraft.world.entity.decoration.ItemFrame;
import net.minecraft.world.entity.item.ItemEntity;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.phys.Vec3;
import org.pioneers.renderer.PioneersRenderer;

/**
 * Light carried by entities and the items they hold. A box around the camera is flooded again from the
 * interpolated positions as fast as the worker keeps up, so it is stopped by walls and tinted by glass.
 */
final class DynamicVolume {
    private static final int WIDTH = 128, HEIGHT = 64;
    private static final int MAX_LIGHTS = 160;
    /** Lights further than this from the camera sideways cannot light anything inside the box. */
    private static final double GATHER = WIDTH / 2.0 + 14;

    record Light(double x, double y, double z, int level, int color) {
    }

    private record Job(int originX, int originY, int originZ, List<Light> lights) {
    }

    private record Result(int originX, int originY, int originZ, int x, int y, int z, int w, int h, int d,
            byte[] pixels) {
    }

    final Texture3d texture = Texture3d.rgba(WIDTH, HEIGHT, WIDTH, true, false);
    /** World block position of the texel corner (0,0,0) of what is currently uploaded. */
    int originX, originY, originZ;
    private int boxX, boxY, boxZ, boxW, boxH, boxD;

    private final Cells cells;
    private final LongFunction<Cells.Snapshot> snapshots;
    private final SynchronousQueue<Job> jobs = new SynchronousQueue<>();
    private final AtomicReference<Result> finished = new AtomicReference<>();
    private boolean busy;
    private final Thread worker;
    private int lightCount;

    // worker scratch
    private final Flood flood = new Flood(WIDTH, HEIGHT, WIDTH);
    private final byte[] pixels = new byte[WIDTH * HEIGHT * WIDTH * 4];
    private long lastSection = Long.MIN_VALUE;
    private Cells.Snapshot lastSnapshot;

    DynamicVolume(Cells cells, LongFunction<Cells.Snapshot> snapshots) {
        this.cells = cells;
        this.snapshots = snapshots;
        worker = new Thread(this::work, "pioneers-moving-light");
        worker.setDaemon(true);
        worker.start();
    }

    int lightCount() {
        return lightCount;
    }

    /** Uploads whatever the worker finished and, if it is free, gives it this frame's lights. */
    void frame(ClientLevel level, Vec3 camera, float partialTick, boolean enabled) {
        Result result = finished.getAndSet(null);
        if (result != null) {
            busy = false;
            apply(result);
        }
        if (busy) return;
        List<Light> lights = enabled ? gather(level, camera, partialTick) : List.of();
        lightCount = lights.size();
        if (lights.isEmpty()) {
            clearBox();
            return;
        }
        // snapped, so the box does not slide on every step
        int x = Math.floorDiv((int) Math.floor(camera.x) - WIDTH / 2, 8) * 8;
        int y = Math.floorDiv((int) Math.floor(camera.y) - HEIGHT / 2, 8) * 8;
        int z = Math.floorDiv((int) Math.floor(camera.z) - WIDTH / 2, 8) * 8;
        // offer fails while the worker is still going back to wait; the next frame takes it
        busy = jobs.offer(new Job(x, y, z, lights));
    }

    private void apply(Result result) {
        clearBox();
        originX = result.originX;
        originY = result.originY;
        originZ = result.originZ;
        if (result.pixels == null) return;
        boxX = result.x;
        boxY = result.y;
        boxZ = result.z;
        boxW = result.w;
        boxH = result.h;
        boxD = result.d;
        texture.upload(boxX, boxY, boxZ, boxW, boxH, boxD, result.pixels);
    }

    private void clearBox() {
        if (boxW == 0) return;
        texture.clear(boxX, boxY, boxZ, boxW, boxH, boxD);
        boxW = boxH = boxD = 0;
    }

    private static List<Light> gather(ClientLevel level, Vec3 camera, float partialTick) {
        List<Light> lights = new ArrayList<>();
        for (Entity entity : level.entitiesForRendering()) {
            if (Math.abs(entity.getX() - camera.x) > GATHER || Math.abs(entity.getZ() - camera.z) > GATHER
                    || Math.abs(entity.getY() - camera.y) > HEIGHT / 2.0 + 14
                    || entity.isSpectator()) {
                continue;
            }
            Vec3 at = entity.getPosition(partialTick);
            double middle = at.y + entity.getBbHeight() * 0.5;
            int own = LightProps.entityLevel(entity.getType());
            if (own > 0) {
                lights.add(new Light(at.x, middle, at.z, own, LightProps.entity(entity.getType()).color()));
            }
            if (entity.isOnFire()) lights.add(new Light(at.x, middle, at.z, 15, Palette.FIRE));
            if (entity instanceof ItemEntity item) {
                add(lights, item.getItem(), at.x, at.y + 0.4, at.z);
            } else if (entity instanceof ItemFrame frame) {
                add(lights, frame.getItem(), at.x, at.y, at.z);
            } else if (entity instanceof LivingEntity living && !(living.isInvisible() && own > 0)) {
                double hand = at.y + entity.getBbHeight() * 0.6;
                add(lights, living.getMainHandItem(), at.x, hand, at.z);
                add(lights, living.getOffhandItem(), at.x, hand, at.z);
            }
        }
        if (lights.size() > MAX_LIGHTS) {
            lights.sort(Comparator.comparingDouble(light -> camera.distanceToSqr(light.x, light.y, light.z)));
            return new ArrayList<>(lights.subList(0, MAX_LIGHTS));
        }
        return lights;
    }

    private static void add(List<Light> lights, ItemStack stack, double x, double y, double z) {
        if (stack.isEmpty()) return;
        int level = LightProps.itemLevel(stack.getItem());
        if (level > 0) lights.add(new Light(x, y, z, level, LightProps.item(stack.getItem()).color()));
    }

    private void work() {
        while (!Thread.currentThread().isInterrupted()) {
            Job job;
            try {
                job = jobs.take();
            } catch (InterruptedException e) {
                return;
            }
            try {
                finished.set(compute(job));
            } catch (RuntimeException e) {
                PioneersRenderer.LOGGER.error("Moving light worker failed", e);
                finished.set(new Result(job.originX, job.originY, job.originZ, 0, 0, 0, 0, 0, 0, null));
            }
        }
    }

    private Cells.Cell cell(Job job, int x, int y, int z) {
        int wx = job.originX + x, wy = job.originY + y, wz = job.originZ + z;
        long section = SectionPos.asLong(wx >> 4, wy >> 4, wz >> 4);
        if (section != lastSection) {
            lastSection = section;
            lastSnapshot = snapshots.apply(section);
        }
        if (lastSnapshot == null || lastSnapshot.cells() == null) return Cells.AIR;
        return cells.get(lastSnapshot.cells()[(wy & 15) << 8 | (wz & 15) << 4 | (wx & 15)]);
    }

    private Result compute(Job job) {
        lastSection = Long.MIN_VALUE;
        IntOpenHashSet colors = new IntOpenHashSet();
        job.lights.forEach(light -> colors.add(light.color));
        int[] min = {WIDTH, HEIGHT, WIDTH};
        int[] max = {-1, -1, -1};
        List<int[]> written = new ArrayList<>();
        for (int color : colors) {
            flood.begin();
            for (Light light : job.lights) {
                if (light.color == color) seed(job, light);
            }
            flood.run((x, y, z) -> cell(job, x, y, z));
            for (int i = 0; i < flood.touched.size(); i++) {
                int index = flood.touched.getInt(i);
                int y = index / (WIDTH * WIDTH), z = index / WIDTH % WIDTH, x = index % WIDTH;
                Flood.composite(pixels, index * 4, flood.levelAt(index), color, flood.tintAt(index));
                min[0] = Math.min(min[0], x);
                min[1] = Math.min(min[1], y);
                min[2] = Math.min(min[2], z);
                max[0] = Math.max(max[0], x);
                max[1] = Math.max(max[1], y);
                max[2] = Math.max(max[2], z);
            }
            written.add(flood.touched.toIntArray());
        }
        if (max[0] < 0) return new Result(job.originX, job.originY, job.originZ, 0, 0, 0, 0, 0, 0, null);
        int w = max[0] - min[0] + 1, h = max[1] - min[1] + 1, d = max[2] - min[2] + 1;
        byte[] box = new byte[w * h * d * 4];
        for (int z = 0; z < d; z++) {
            for (int y = 0; y < h; y++) {
                System.arraycopy(pixels, flood.index(min[0], min[1] + y, min[2] + z) * 4, box, (z * h + y) * w * 4, w * 4);
            }
        }
        for (int[] indices : written) {
            for (int index : indices) Arrays.fill(pixels, index * 4, index * 4 + 4, (byte) 0);
        }
        return new Result(job.originX, job.originY, job.originZ, min[0], min[1], min[2], w, h, d, box);
    }

    /** Starts the eight blocks around the light at levels that fall off with distance, so movement is smooth. */
    private void seed(Job job, Light light) {
        double x = light.x - job.originX, y = light.y - job.originY, z = light.z - job.originZ;
        int baseX = (int) Math.floor(x - 0.5), baseY = (int) Math.floor(y - 0.5), baseZ = (int) Math.floor(z - 0.5);
        for (int corner = 0; corner < 8; corner++) {
            int cx = baseX + (corner & 1), cy = baseY + (corner >> 1 & 1), cz = baseZ + (corner >> 2 & 1);
            if (cx < 0 || cy < 0 || cz < 0 || cx >= WIDTH || cy >= HEIGHT || cz >= WIDTH) continue;
            if (cell(job, cx, cy, cz).opacity() >= 15) continue;
            double distance = Math.abs(cx + 0.5 - x) + Math.abs(cy + 0.5 - y) + Math.abs(cz + 0.5 - z);
            flood.seed(cx, cy, cz, (int) Math.round((light.level - Math.max(0, distance - 0.5)) * Flood.STEP));
        }
    }

    void close() {
        worker.interrupt();
        texture.delete();
    }
}

package org.pioneers.renderer.color;

import it.unimi.dsi.fastutil.ints.IntOpenHashSet;
import it.unimi.dsi.fastutil.longs.LongArrayList;
import it.unimi.dsi.fastutil.longs.LongLinkedOpenHashSet;
import java.util.Arrays;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.ConcurrentLinkedQueue;
import java.util.concurrent.PriorityBlockingQueue;
import net.minecraft.client.multiplayer.ClientLevel;
import net.minecraft.core.SectionPos;
import net.minecraft.world.level.chunk.LevelChunk;
import org.pioneers.renderer.PioneersRenderer;

/**
 * The colour of block light around the camera, one 16 block section at a time. The textures wrap, so moving
 * only replaces the sections that came into range. A worker floods each section from its 3x3x3 neighbourhood,
 * which holds every light that can reach it.
 */
final class StaticVolume {
    private static final int HEIGHT_SECTIONS = 8;
    private static final long NONE = Long.MIN_VALUE;
    private static final int UPLOADS_PER_FRAME = 96;

    private record Task(long section, double priority) implements Comparable<Task> {
        @Override
        public int compareTo(Task other) {
            return Double.compare(priority, other.priority);
        }
    }

    private record Result(long section, int epoch, byte[] light, byte[] filter, byte[] shade) {
    }

    private final Cells cells;
    final int sectionsWide;
    final Texture3d light;
    final Texture3d filter;
    /** How much sunlight each block stops: what the shadow rays step through. */
    final Texture3d shade;
    /** One texel per section: 255 where there is anything in {@link #filter} worth stepping through. */
    final Texture3d coarse;

    private final long[] owner;
    private final boolean[] hasLight;
    private final boolean[] hasFilter;
    private final boolean[] hasShade;

    private final ConcurrentHashMap<Long, Cells.Snapshot> snapshots = new ConcurrentHashMap<>();
    private final LongLinkedOpenHashSet needSnapshot = new LongLinkedOpenHashSet();
    private final ConcurrentHashMap<Long, Boolean> queued = new ConcurrentHashMap<>();
    private final PriorityBlockingQueue<Task> tasks = new PriorityBlockingQueue<>();
    private final ConcurrentLinkedQueue<Result> results = new ConcurrentLinkedQueue<>();
    private final Thread worker;
    private volatile boolean closed;
    private volatile int epoch;
    private volatile int cameraX, cameraY, cameraZ;
    private boolean placed;

    // worker scratch
    private final Flood flood = new Flood(48, 48, 48);
    private final short[] region = new short[48 * 48 * 48];

    StaticVolume(Cells cells, int rangeChunks) {
        this.cells = cells;
        sectionsWide = rangeChunks * 2;
        int blocks = sectionsWide * 16;
        light = Texture3d.rgba(blocks, HEIGHT_SECTIONS * 16, blocks, true, true);
        filter = Texture3d.rgba(blocks, HEIGHT_SECTIONS * 16, blocks, false, true);
        shade = Texture3d.red(blocks, HEIGHT_SECTIONS * 16, blocks);
        coarse = Texture3d.red(sectionsWide, HEIGHT_SECTIONS, sectionsWide);
        owner = new long[sectionsWide * HEIGHT_SECTIONS * sectionsWide];
        hasLight = new boolean[owner.length];
        hasFilter = new boolean[owner.length];
        hasShade = new boolean[owner.length];
        Arrays.fill(owner, NONE);
        worker = new Thread(this::work, "pioneers-light");
        worker.setDaemon(true);
        worker.setPriority(Thread.NORM_PRIORITY - 1);
        worker.start();
    }

    /** Horizontal and vertical reach from the camera that is always inside the window, in blocks. */
    int reachXz() {
        return (sectionsWide / 2 - 1) * 16;
    }

    int reachY() {
        return (HEIGHT_SECTIONS / 2 - 1) * 16;
    }

    private int slot(int x, int y, int z) {
        return (Math.floorMod(y, HEIGHT_SECTIONS) * sectionsWide + Math.floorMod(z, sectionsWide)) * sectionsWide
                + Math.floorMod(x, sectionsWide);
    }

    private boolean inWindow(int x, int y, int z, int margin) {
        int half = sectionsWide / 2, halfY = HEIGHT_SECTIONS / 2;
        return x >= cameraX - half - margin && x < cameraX + half + margin
                && z >= cameraZ - half - margin && z < cameraZ + half + margin
                && y >= cameraY - halfY - margin && y < cameraY + halfY + margin;
    }

    /** Re-centres on the camera's section. */
    void follow(int x, int y, int z) {
        if (placed && x == cameraX && y == cameraY && z == cameraZ) return;
        placed = true;
        cameraX = x;
        cameraY = y;
        cameraZ = z;
        int half = sectionsWide / 2, halfY = HEIGHT_SECTIONS / 2;
        LongArrayList entered = new LongArrayList();
        for (int sy = y - halfY; sy < y + halfY; sy++) {
            for (int sz = z - half; sz < z + half; sz++) {
                for (int sx = x - half; sx < x + half; sx++) {
                    int slot = slot(sx, sy, sz);
                    long section = SectionPos.asLong(sx, sy, sz);
                    if (owner[slot] == section) continue;
                    owner[slot] = section;
                    write(slot, sx, sy, sz, null, null, null);
                    entered.add(section);
                }
            }
        }
        snapshots.keySet().removeIf(section ->
                !inWindow(SectionPos.x(section), SectionPos.y(section), SectionPos.z(section), 1));
        // nearest first; neighbours one past the window still feed lights into it
        entered.sort((a, b) -> Double.compare(distance(a), distance(b)));
        for (long section : entered) {
            for (int dy = -1; dy <= 1; dy++) {
                for (int dz = -1; dz <= 1; dz++) {
                    for (int dx = -1; dx <= 1; dx++) {
                        long near = SectionPos.offset(section, dx, dy, dz);
                        if (!snapshots.containsKey(near)) needSnapshot.add(near);
                    }
                }
            }
            if (snapshots.containsKey(section)) enqueue(section);
        }
    }

    private double distance(long section) {
        double dx = SectionPos.x(section) - cameraX;
        double dy = SectionPos.y(section) - cameraY;
        double dz = SectionPos.z(section) - cameraZ;
        return dx * dx + dy * dy + dz * dz;
    }

    /** Takes block data off the level, within a time budget. */
    void takeSnapshots(ClientLevel level, long budgetNanos) {
        long start = System.nanoTime();
        while (!needSnapshot.isEmpty() && System.nanoTime() - start < budgetNanos) {
            long section = needSnapshot.removeFirstLong();
            int x = SectionPos.x(section), y = SectionPos.y(section), z = SectionPos.z(section);
            if (!inWindow(x, y, z, 1)) continue;
            LevelChunk chunk = level.getChunkSource().getChunkNow(x, z);
            if (chunk == null) continue;
            int index = y - level.getMinSection();
            Cells.Snapshot next = index < 0 || index >= chunk.getSectionsCount()
                    ? Cells.Snapshot.EMPTY : cells.snapshot(chunk.getSection(index));
            Cells.Snapshot previous = snapshots.put(section, next);
            if (previous != null && previous.sameAs(next)) continue;
            for (int dy = -1; dy <= 1; dy++) {
                for (int dz = -1; dz <= 1; dz++) {
                    for (int dx = -1; dx <= 1; dx++) {
                        long near = SectionPos.offset(section, dx, dy, dz);
                        if (inWindow(x + dx, y + dy, z + dz, 0)) enqueue(near);
                    }
                }
            }
        }
    }

    /** A block changed in this section; it is looked at again on the next pass. */
    void changed(long section) {
        if (snapshots.containsKey(section)) needSnapshot.addAndMoveToFirst(section);
    }

    void chunkLoaded(ClientLevel level, int x, int z) {
        for (int y = level.getMinSection(); y < level.getMaxSection(); y++) {
            if (inWindow(x, y, z, 1)) needSnapshot.add(SectionPos.asLong(x, y, z));
        }
    }

    /** The colours changed: read every section again. The old light shows until the new one arrives. */
    void refresh() {
        epoch++;
        snapshots.clear();
        tasks.clear();
        queued.clear();
        needSnapshot.clear();
        Arrays.fill(owner, NONE);
        placed = false;
    }

    Cells.Snapshot snapshot(long section) {
        return snapshots.get(section);
    }

    int pending() {
        return needSnapshot.size() + queued.size() + results.size();
    }

    private void enqueue(long section) {
        if (queued.putIfAbsent(section, Boolean.TRUE) == null) tasks.add(new Task(section, distance(section)));
    }

    void upload() {
        for (int i = 0; i < UPLOADS_PER_FRAME; i++) {
            Result result = results.poll();
            if (result == null) return;
            int x = SectionPos.x(result.section), y = SectionPos.y(result.section), z = SectionPos.z(result.section);
            int slot = slot(x, y, z);
            if (result.epoch != epoch || owner[slot] != result.section) continue;
            write(slot, x, y, z, result.light, result.filter, result.shade);
        }
    }

    private void write(int slot, int x, int y, int z, byte[] lightPixels, byte[] filterPixels, byte[] shadePixels) {
        int tx = Math.floorMod(x, sectionsWide), ty = Math.floorMod(y, HEIGHT_SECTIONS), tz = Math.floorMod(z, sectionsWide);
        if (lightPixels != null || hasLight[slot]) {
            light.upload(tx * 16, ty * 16, tz * 16, 16, 16, 16, lightPixels);
            hasLight[slot] = lightPixels != null;
        }
        if (shadePixels != null || hasShade[slot]) {
            shade.upload(tx * 16, ty * 16, tz * 16, 16, 16, 16, shadePixels);
            hasShade[slot] = shadePixels != null;
        }
        if (filterPixels != null || hasFilter[slot]) {
            filter.upload(tx * 16, ty * 16, tz * 16, 16, 16, 16, filterPixels);
            coarse.upload(tx, ty, tz, 1, 1, 1, filterPixels != null ? new byte[] {(byte) 255} : null);
            hasFilter[slot] = filterPixels != null;
        }
    }

    private void work() {
        while (!closed) {
            try {
                Task task = tasks.take();
                // removed first: a change during the computation queues it again
                queued.remove(task.section);
                int started = epoch;
                Result result = compute(task.section, started);
                if (result != null) results.add(result);
            } catch (InterruptedException e) {
                return;
            } catch (RuntimeException e) {
                PioneersRenderer.LOGGER.error("Colour light worker failed on a section", e);
            }
        }
    }

    private Result compute(long section, int started) {
        Cells.Snapshot centre = snapshots.get(section);
        if (centre == null) return null;
        Cells.Snapshot[] near = new Cells.Snapshot[27];
        boolean emits = false;
        for (int i = 0; i < 27; i++) {
            near[i] = snapshots.get(SectionPos.offset(section, i % 3 - 1, i / 9 - 1, i / 3 % 3 - 1));
            emits |= near[i] != null && near[i].emits();
        }
        byte[] filterPixels = centre.filters() ? filterPixels(centre) : null;
        byte[] lightPixels = emits ? flood(near) : null;
        return new Result(section, started, lightPixels, filterPixels, shadePixels(centre));
    }

    /** One byte per block, laid out like the light pixels (x fastest, then y, then z); null when nothing casts. */
    private byte[] shadePixels(Cells.Snapshot snapshot) {
        if (snapshot.cells() == null) return null;
        byte[] pixels = new byte[4096];
        boolean any = false;
        for (int y = 0; y < 16; y++) {
            for (int z = 0; z < 16; z++) {
                for (int x = 0; x < 16; x++) {
                    int shade = cells.get(snapshot.cells()[y << 8 | z << 4 | x]).shade();
                    if (shade == 0) continue;
                    pixels[(z * 16 + y) * 16 + x] = (byte) shade;
                    any = true;
                }
            }
        }
        return any ? pixels : null;
    }

    private byte[] filterPixels(Cells.Snapshot snapshot) {
        byte[] pixels = new byte[4096 * 4];
        for (int y = 0; y < 16; y++) {
            for (int z = 0; z < 16; z++) {
                for (int x = 0; x < 16; x++) {
                    Cells.Cell cell = cells.get(snapshot.cells()[y << 8 | z << 4 | x]);
                    if (!cell.filters()) continue;
                    int at = ((z * 16 + y) * 16 + x) * 4;
                    pixels[at] = (byte) (cell.filter() >> 16);
                    pixels[at + 1] = (byte) (cell.filter() >> 8);
                    pixels[at + 2] = (byte) cell.filter();
                    pixels[at + 3] = (byte) 255;
                }
            }
        }
        return pixels;
    }

    private byte[] flood(Cells.Snapshot[] near) {
        // lay the 27 sections out as one box
        for (int i = 0; i < 27; i++) {
            int ox = i % 3 * 16, oy = i / 9 * 16, oz = i / 3 % 3 * 16;
            short[] source = near[i] == null ? null : near[i].cells();
            for (int y = 0; y < 16; y++) {
                for (int z = 0; z < 16; z++) {
                    int at = flood.index(ox, oy + y, oz + z);
                    if (source == null) Arrays.fill(region, at, at + 16, (short) 0);
                    else System.arraycopy(source, y << 8 | z << 4, region, at, 16);
                }
            }
        }
        IntOpenHashSet colors = new IntOpenHashSet();
        LongArrayList emitters = new LongArrayList();
        for (int i = 0; i < 27; i++) {
            if (near[i] == null || !near[i].emits()) continue;
            int ox = i % 3 * 16, oy = i / 9 * 16, oz = i / 3 % 3 * 16;
            for (int y = oy; y < oy + 16; y++) {
                for (int z = oz; z < oz + 16; z++) {
                    for (int x = ox; x < ox + 16; x++) {
                        Cells.Cell cell = cells.get(region[flood.index(x, y, z)]);
                        // too far to reach the middle section
                        if (cell.emission() == 0
                                || outside(x) + outside(y) + outside(z) >= cell.emission()) continue;
                        colors.add(cell.color());
                        emitters.add((long) cell.color() << 32 | flood.index(x, y, z));
                    }
                }
            }
        }
        if (colors.isEmpty()) return null;
        byte[] pixels = new byte[4096 * 4];
        Flood.CellSource source = (x, y, z) -> cells.get(region[(y * 48 + z) * 48 + x]);
        for (int color : colors) {
            flood.begin();
            for (long emitter : emitters) {
                if ((int) (emitter >>> 32) != color) continue;
                int index = (int) emitter;
                int y = index / (48 * 48), z = index / 48 % 48, x = index % 48;
                flood.seed(x, y, z, cells.get(region[index]).emission() * Flood.STEP);
            }
            flood.run(source);
            for (int y = 0; y < 16; y++) {
                for (int z = 0; z < 16; z++) {
                    for (int x = 0; x < 16; x++) {
                        int index = flood.index(x + 16, y + 16, z + 16);
                        int value = flood.levelAt(index);
                        if (value > 0) {
                            Flood.composite(pixels, ((z * 16 + y) * 16 + x) * 4, value, color, flood.tintAt(index));
                        }
                    }
                }
            }
        }
        return pixels;
    }

    /** How far a coordinate in the 48 box is from the middle section. */
    private static int outside(int v) {
        return v < 16 ? 16 - v : v > 31 ? v - 31 : 0;
    }

    void close() {
        closed = true;
        worker.interrupt();
        light.delete();
        filter.delete();
        shade.delete();
        coarse.delete();
    }
}

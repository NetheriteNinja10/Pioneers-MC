package org.pioneers.renderer.color;

import it.unimi.dsi.fastutil.ints.IntArrayList;

/**
 * Block light style flood fill for one colour over a box, carrying the tint picked up from glass.
 * Levels are in sixteenths of a block light level so moving lights can start between blocks.
 * Several colours are mixed by running this once per colour and keeping the brightest of each channel.
 */
final class Flood {
    static final int STEP = 16;
    static final int FULL = 15 * STEP;

    interface CellSource {
        Cells.Cell at(int x, int y, int z);
    }

    private final int width, height, depth;
    private final int[] level;
    private final int[] tint;
    private final int[] generation;
    private final IntArrayList[] buckets = new IntArrayList[FULL + 1];
    /** Indices reached by the current colour. */
    final IntArrayList touched = new IntArrayList();
    private int current;

    Flood(int width, int height, int depth) {
        this.width = width;
        this.height = height;
        this.depth = depth;
        level = new int[width * height * depth];
        tint = new int[level.length];
        generation = new int[level.length];
        for (int i = 0; i < buckets.length; i++) buckets[i] = new IntArrayList();
    }

    int index(int x, int y, int z) {
        return (y * depth + z) * width + x;
    }

    int levelAt(int index) {
        return generation[index] == current ? level[index] : 0;
    }

    int tintAt(int index) {
        return tint[index];
    }

    void begin() {
        current++;
        touched.clear();
    }

    void seed(int x, int y, int z, int value) {
        if (x < 0 || y < 0 || z < 0 || x >= width || y >= height || z >= depth) return;
        raise(index(x, y, z), Math.min(value, FULL), 0xFFFFFF);
    }

    private void raise(int index, int value, int color) {
        if (value <= 0) return;
        if (generation[index] != current) {
            generation[index] = current;
            level[index] = value;
            tint[index] = color;
            buckets[value].add(index);
            touched.add(index);
        } else if (level[index] < value) {
            level[index] = value;
            tint[index] = color;
            buckets[value].add(index);
        } else if (level[index] == value) {
            tint[index] = brightest(tint[index], color);
        }
    }

    void run(CellSource cells) {
        int plane = width * depth;
        for (int value = FULL; value > 0; value--) {
            IntArrayList bucket = buckets[value];
            for (int i = 0; i < bucket.size(); i++) {
                int index = bucket.getInt(i);
                if (level[index] != value) continue;
                int y = index / plane;
                int rest = index - y * plane;
                int z = rest / width;
                int x = rest - z * width;
                int closed = cells.at(x, y, z).closedFaces();
                // same order as Direction: down, up, north, south, west, east
                for (int face = 0; face < 6; face++) {
                    if ((closed & 1 << face) != 0) continue;
                    int nx = x, ny = y, nz = z;
                    switch (face) {
                        case 0 -> ny--;
                        case 1 -> ny++;
                        case 2 -> nz--;
                        case 3 -> nz++;
                        case 4 -> nx--;
                        default -> nx++;
                    }
                    if (nx < 0 || ny < 0 || nz < 0 || nx >= width || ny >= height || nz >= depth) continue;
                    Cells.Cell next = cells.at(nx, ny, nz);
                    if (next.opacity() >= 15 || (next.closedFaces() & 1 << (face ^ 1)) != 0) continue;
                    int passed = value - STEP * Math.max(1, next.opacity());
                    if (passed <= 0) continue;
                    raise(index(nx, ny, nz), passed, next.filters() ? multiply(tint[index], next.filter()) : tint[index]);
                }
            }
            bucket.clear();
        }
    }

    /**
     * Adds a reached cell to an RGBA pixel: rgb is colour times tint times brightness, a is brightness,
     * so the shader recovers the colour as rgb / a even after filtering between texels.
     */
    static void composite(byte[] pixels, int offset, int value, int color, int tint) {
        int r = channel(color, tint, 16, value);
        int g = channel(color, tint, 8, value);
        int b = channel(color, tint, 0, value);
        int a = (value * 255 + FULL / 2) / FULL;
        if (r > (pixels[offset] & 0xFF)) pixels[offset] = (byte) r;
        if (g > (pixels[offset + 1] & 0xFF)) pixels[offset + 1] = (byte) g;
        if (b > (pixels[offset + 2] & 0xFF)) pixels[offset + 2] = (byte) b;
        if (a > (pixels[offset + 3] & 0xFF)) pixels[offset + 3] = (byte) a;
    }

    private static int channel(int color, int tint, int shift, int value) {
        int mixed = (color >> shift & 0xFF) * (tint >> shift & 0xFF) / 255;
        return (mixed * value + FULL / 2) / FULL;
    }

    private static int multiply(int a, int b) {
        int r = (a >> 16 & 0xFF) * (b >> 16 & 0xFF) / 255;
        int g = (a >> 8 & 0xFF) * (b >> 8 & 0xFF) / 255;
        int bl = (a & 0xFF) * (b & 0xFF) / 255;
        return r << 16 | g << 8 | bl;
    }

    private static int brightest(int a, int b) {
        return Math.max(a & 0xFF0000, b & 0xFF0000) | Math.max(a & 0xFF00, b & 0xFF00) | Math.max(a & 0xFF, b & 0xFF);
    }
}

package org.pioneers.renderer.color;

import java.nio.ByteBuffer;
import org.lwjgl.BufferUtils;
import org.lwjgl.opengl.GL;
import org.lwjgl.opengl.GL11;
import org.lwjgl.opengl.GL12;
import org.lwjgl.opengl.GL14;
import org.lwjgl.opengl.GL15;
import org.lwjgl.opengl.GL21;
import org.lwjgl.opengl.GL30;
import org.lwjgl.opengl.GL45;

/**
 * A 3D texture written with direct state access, so Minecraft's cached bindings stay true.
 * Render thread only.
 */
final class Texture3d {
    private static ByteBuffer staging = BufferUtils.createByteBuffer(1 << 16);

    final int id;
    final int width, height, depth;
    private final int format;
    private final int pixelBytes;

    private Texture3d(int width, int height, int depth, int internalFormat, int format, int pixelBytes,
            int filter, int wrap) {
        this.width = width;
        this.height = height;
        this.depth = depth;
        this.format = format;
        this.pixelBytes = pixelBytes;
        id = GL45.glCreateTextures(GL12.GL_TEXTURE_3D);
        GL45.glTextureStorage3D(id, 1, internalFormat, width, height, depth);
        GL45.glTextureParameteri(id, GL11.GL_TEXTURE_MIN_FILTER, filter);
        GL45.glTextureParameteri(id, GL11.GL_TEXTURE_MAG_FILTER, filter);
        GL45.glTextureParameteri(id, GL11.GL_TEXTURE_WRAP_S, wrap);
        GL45.glTextureParameteri(id, GL11.GL_TEXTURE_WRAP_T, wrap);
        GL45.glTextureParameteri(id, GL12.GL_TEXTURE_WRAP_R, wrap);
        clear(0, 0, 0, width, height, depth);
    }

    static boolean supported() {
        var capabilities = GL.getCapabilities();
        return capabilities.OpenGL45 || capabilities.GL_ARB_direct_state_access;
    }

    static Texture3d rgba(int width, int height, int depth, boolean smooth, boolean repeat) {
        return new Texture3d(width, height, depth, GL11.GL_RGBA8, GL11.GL_RGBA, 4,
                smooth ? GL11.GL_LINEAR : GL11.GL_NEAREST, repeat ? GL14.GL_REPEAT : GL14.GL_CLAMP_TO_BORDER);
    }

    static Texture3d red(int width, int height, int depth) {
        return new Texture3d(width, height, depth, GL30.GL_R8, GL11.GL_RED, 1, GL11.GL_NEAREST, GL14.GL_REPEAT);
    }

    /** Writes a box; a null source writes zeros. */
    void upload(int x, int y, int z, int w, int h, int d, byte[] pixels) {
        int size = w * h * d * pixelBytes;
        if (size == 0) return;
        if (staging.capacity() < size) staging = BufferUtils.createByteBuffer(Math.max(size, staging.capacity() * 2));
        staging.clear();
        if (pixels == null) {
            for (int i = 0; i < size; i++) staging.put((byte) 0);
        } else {
            staging.put(pixels, 0, size);
        }
        staging.flip();
        GL15.glBindBuffer(GL21.GL_PIXEL_UNPACK_BUFFER, 0);
        GL11.glPixelStorei(GL11.GL_UNPACK_ROW_LENGTH, 0);
        GL11.glPixelStorei(GL11.GL_UNPACK_SKIP_PIXELS, 0);
        GL11.glPixelStorei(GL11.GL_UNPACK_SKIP_ROWS, 0);
        GL11.glPixelStorei(GL12.GL_UNPACK_SKIP_IMAGES, 0);
        GL11.glPixelStorei(GL12.GL_UNPACK_IMAGE_HEIGHT, 0);
        GL11.glPixelStorei(GL11.GL_UNPACK_ALIGNMENT, 1);
        GL45.glTextureSubImage3D(id, 0, x, y, z, w, h, d, format, GL11.GL_UNSIGNED_BYTE, staging);
        GL11.glPixelStorei(GL11.GL_UNPACK_ALIGNMENT, 4);
    }

    void clear(int x, int y, int z, int w, int h, int d) {
        // in slabs, so clearing a whole volume does not need a buffer its size
        for (int slab = 0; slab < d; slab += 16) {
            upload(x, y, z + slab, w, h, Math.min(16, d - slab), null);
        }
    }

    void delete() {
        GL11.glDeleteTextures(id);
    }
}

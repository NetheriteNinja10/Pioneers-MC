package org.pioneers.renderer.post;

import com.mojang.blaze3d.pipeline.RenderTarget;
import com.mojang.blaze3d.platform.GlStateManager;
import com.mojang.blaze3d.shaders.FogShape;
import com.mojang.blaze3d.systems.RenderSystem;
import java.io.IOException;
import java.io.InputStream;
import java.nio.charset.StandardCharsets;
import java.util.HashMap;
import java.util.Map;
import net.minecraft.client.Camera;
import net.minecraft.client.Minecraft;
import net.minecraft.world.level.material.FogType;
import org.joml.Matrix4f;
import org.joml.Quaternionf;
import org.joml.Vector3f;
import org.joml.Vector4f;
import org.lwjgl.opengl.GL11;
import org.lwjgl.opengl.GL12;
import org.lwjgl.opengl.GL13;
import org.lwjgl.opengl.GL20;
import org.lwjgl.opengl.GL30;
import org.lwjgl.opengl.GL33;
import org.lwjgl.opengl.GL43;
import org.lwjgl.opengl.GL45;
import org.pioneers.renderer.PioneersRenderer;
import org.pioneers.renderer.RenderConfig;
import org.pioneers.renderer.mixin.RenderTargetAccessor;
import org.pioneers.renderer.sky.SkyState;

/**
 * Full screen effects after the world and hand are drawn and before the interface: atmospheric haze, bloom, god rays,
 * lens flare, tone mapping and grading. Render thread only. All GL state it touches is put back afterwards.
 */
public final class PostProcessor {
    private static final int UNIT = 24;
    private static final int LEVELS = 4;

    private static final class Program {
        final int id;
        final Map<String, Integer> uniforms = new HashMap<>();

        Program(int id) {
            this.id = id;
        }

        int loc(String name) {
            return uniforms.computeIfAbsent(name, n -> GL20.glGetUniformLocation(id, n));
        }
    }

    private static boolean failed;
    private static int vao;
    private static Program down, up, rays, composite;
    private static int width, height;
    private static int sceneTexture;
    private static final int[] BLOOM_TEXTURE = new int[LEVELS];
    private static final int[] BLOOM_FBO = new int[LEVELS];
    private static int raysTexture, raysFbo;

    private static final Matrix4f PROJECTION = new Matrix4f();

    private PostProcessor() {
    }

    /** The projection the world was drawn with; the mixin hands it over each frame. */
    public static void setProjection(Matrix4f projection) {
        PROJECTION.set(projection);
    }

    public static boolean wanted() {
        RenderConfig.Data c = RenderConfig.settings;
        return !PioneersRenderer.DISABLED && !failed && (c.bloom || c.godRays || c.lensFlare || c.fog || c.grading);
    }

    public static void render(Minecraft mc, Camera camera) {
        if (!wanted() || mc.level == null) return;
        try {
            draw(mc, camera);
        } catch (RuntimeException e) {
            failed = true;
            PioneersRenderer.LOGGER.error("Post processing failed and is turned off for this session", e);
            release();
        }
    }

    private static void draw(Minecraft mc, Camera camera) {
        RenderConfig.Data config = RenderConfig.settings;
        RenderTarget target = mc.getMainRenderTarget();
        if (target.width < 16 || target.height < 16) return;
        if (!ensure(target)) return;

        int oldProgram = GL11.glGetInteger(GL20.GL_CURRENT_PROGRAM);
        int oldVao = GL11.glGetInteger(GL30.GL_VERTEX_ARRAY_BINDING);
        RenderSystem.disableBlend();
        RenderSystem.disableDepthTest();
        RenderSystem.disableCull();
        RenderSystem.depthMask(false);
        GL30.glBindVertexArray(vao);

        // the light on screen
        Quaternionf rotation = camera.rotation();
        Vector3f view = new Vector3f(SkyState.LIGHT_DIRECTION[0], SkyState.LIGHT_DIRECTION[1],
                SkyState.LIGHT_DIRECTION[2]);
        new Quaternionf(rotation).conjugate().transform(view);
        Vector4f clip = new Vector4f(view.x, view.y, view.z, 0).mul(PROJECTION, new Vector4f());
        boolean front = clip.w > 0.0001f;
        float sunU = front ? clip.x / clip.w * 0.5f + 0.5f : 0.5f;
        float sunV = front ? clip.y / clip.w * 0.5f + 0.5f : 0.5f;
        float rain = mc.level.getRainLevel(1.0f);
        float light = SkyState.hasSky ? SkyState.strength * (1 - rain * 0.7f) : 0;
        float depthTexture = ((RenderTargetAccessor) target).pioneers$depthTexture();

        // copy the picture so the final pass can read it while writing to the same target
        GL43.glCopyImageSubData(target.getColorTextureId(), GL11.GL_TEXTURE_2D, 0, 0, 0, 0, sceneTexture,
                GL11.GL_TEXTURE_2D, 0, 0, 0, 0, target.width, target.height, 1);

        boolean bloom = config.bloom;
        if (bloom) drawBloom(config, target);
        if (config.godRays && SkyState.hasSky) {
            GL30.glBindFramebuffer(GL30.GL_FRAMEBUFFER, raysFbo);
            GlStateManager._viewport(0, 0, Math.max(1, width / 2), Math.max(1, height / 2));
            use(rays);
            bind(0, (int) depthTexture);
            GL20.glUniform1i(rays.loc("u_Depth"), UNIT);
            GL20.glUniform4f(rays.loc("u_Sun"), sunU, sunV, light, front ? 1 : 0);
            GL20.glUniform1i(rays.loc("u_Steps"), config.godRaySteps);
            GL11.glDrawArrays(GL11.GL_TRIANGLES, 0, 3);
        }

        // final pass into the main target
        target.bindWrite(true);
        use(composite);
        bind(0, sceneTexture);
        bind(1, bloom ? BLOOM_TEXTURE[0] : sceneTexture);
        bind(2, raysTexture);
        bind(3, (int) depthTexture);
        GL20.glUniform1i(composite.loc("u_Scene"), UNIT);
        GL20.glUniform1i(composite.loc("u_Bloom"), UNIT + 1);
        GL20.glUniform1i(composite.loc("u_Rays"), UNIT + 2);
        GL20.glUniform1i(composite.loc("u_Depth"), UNIT + 3);
        boolean flare = config.lensFlare && SkyState.hasSky && front;
        GL20.glUniform4f(composite.loc("u_Effects"), bloom ? config.bloomStrength : 0,
                config.godRays && SkyState.hasSky ? config.godRayStrength : 0, flare ? config.flareStrength : 0,
                config.fog && camera.getFluidInCamera() == FogType.NONE ? 1 : 0);
        boolean grade = config.grading;
        GL20.glUniform4f(composite.loc("u_Grade"), grade ? config.exposure : 1, grade ? config.contrast : 1,
                grade ? config.saturation : 1, grade ? config.vignette : 0);
        GL20.glUniform1f(composite.loc("u_Tone"), grade ? 0.85f : 0);
        GL20.glUniform4f(composite.loc("u_Sun"), sunU, sunV, light, front ? 1 : 0);
        GL20.glUniform3f(composite.loc("u_SunColor"), SkyState.TINT[0], SkyState.TINT[1], SkyState.TINT[2]);
        GL20.glUniform3f(composite.loc("u_SunView"), view.x, view.y, view.z);
        float[] fog = RenderSystem.getShaderFogColor();
        float density = 0.0035f * config.fogStrength * (1 + rain * 2.5f)
                * (RenderSystem.getShaderFogShape() == FogShape.SPHERE ? 1 : 1);
        GL20.glUniform4f(composite.loc("u_Fog"), fog[0], fog[1], fog[2], density);
        Matrix4f inverse = new Matrix4f(PROJECTION).invert();
        float[] matrix = new float[16];
        inverse.get(matrix);
        GL20.glUniformMatrix4fv(composite.loc("u_InvProj"), false, matrix);
        GL20.glUniform2f(composite.loc("u_Aspect"), (float) target.width / target.height, 0);
        GL11.glDrawArrays(GL11.GL_TRIANGLES, 0, 3);

        // put things back
        GL30.glBindVertexArray(oldVao);
        // Minecraft caches which program it last bound: leave the same one current
        GL20.glUseProgram(oldProgram);
        RenderSystem.depthMask(true);
        RenderSystem.enableDepthTest();
        RenderSystem.enableCull();
    }

    private static void drawBloom(RenderConfig.Data config, RenderTarget target) {
        int levels = Math.min(LEVELS, config.bloomLevels);
        int source = sceneTexture;
        int sw = target.width, sh = target.height;
        use(down);
        GL20.glUniform1i(down.loc("u_Source"), UNIT);
        for (int i = 0; i < levels; i++) {
            int w = Math.max(1, width >> (i + 1)), h = Math.max(1, height >> (i + 1));
            GL30.glBindFramebuffer(GL30.GL_FRAMEBUFFER, BLOOM_FBO[i]);
            GlStateManager._viewport(0, 0, w, h);
            bind(0, source);
            GL20.glUniform2f(down.loc("u_Texel"), 1f / sw, 1f / sh);
            GL20.glUniform2f(down.loc("u_Threshold"), config.bloomThreshold, i == 0 ? 1 : 0);
            GL11.glDrawArrays(GL11.GL_TRIANGLES, 0, 3);
            source = BLOOM_TEXTURE[i];
            sw = w;
            sh = h;
        }
        use(up);
        GL20.glUniform1i(up.loc("u_Source"), UNIT);
        GL11.glEnable(GL11.GL_BLEND);
        GL14Blend.additive();
        for (int i = levels - 1; i > 0; i--) {
            int w = Math.max(1, width >> i), h = Math.max(1, height >> i);
            GL30.glBindFramebuffer(GL30.GL_FRAMEBUFFER, BLOOM_FBO[i - 1]);
            GlStateManager._viewport(0, 0, w, h);
            bind(0, BLOOM_TEXTURE[i]);
            int tw = Math.max(1, width >> (i + 1)), th = Math.max(1, height >> (i + 1));
            GL20.glUniform2f(up.loc("u_Texel"), 1f / tw, 1f / th);
            GL11.glDrawArrays(GL11.GL_TRIANGLES, 0, 3);
        }
        GL11.glDisable(GL11.GL_BLEND);
    }

    /** Raw blend function, kept out of Minecraft's state cache on purpose. */
    private static final class GL14Blend {
        static void additive() {
            org.lwjgl.opengl.GL14.glBlendFunc(GL11.GL_ONE, GL11.GL_ONE);
        }
    }

    private static void use(Program program) {
        GL20.glUseProgram(program.id);
    }

    private static void bind(int offset, int texture) {
        GL33.glBindSampler(UNIT + offset, 0);
        GL45.glBindTextureUnit(UNIT + offset, texture);
    }

    private static boolean ensure(RenderTarget target) {
        if (down == null) {
            down = program("down.fsh");
            up = program("up.fsh");
            rays = program("rays.fsh");
            composite = program("composite.fsh");
            vao = GL45.glCreateVertexArrays();
        }
        if (target.width == width && target.height == height && sceneTexture != 0) return true;
        releaseTargets();
        width = target.width;
        height = target.height;
        sceneTexture = texture(width, height, GL11.GL_RGBA8);
        for (int i = 0; i < LEVELS; i++) {
            BLOOM_TEXTURE[i] = texture(Math.max(1, width >> (i + 1)), Math.max(1, height >> (i + 1)), GL30.GL_RGBA16F);
            BLOOM_FBO[i] = framebuffer(BLOOM_TEXTURE[i]);
        }
        raysTexture = texture(Math.max(1, width / 2), Math.max(1, height / 2), GL30.GL_RGBA16F);
        raysFbo = framebuffer(raysTexture);
        return true;
    }

    private static int texture(int w, int h, int format) {
        int id = GL45.glCreateTextures(GL11.GL_TEXTURE_2D);
        GL45.glTextureStorage2D(id, 1, format, w, h);
        GL45.glTextureParameteri(id, GL11.GL_TEXTURE_MIN_FILTER, GL11.GL_LINEAR);
        GL45.glTextureParameteri(id, GL11.GL_TEXTURE_MAG_FILTER, GL11.GL_LINEAR);
        GL45.glTextureParameteri(id, GL11.GL_TEXTURE_WRAP_S, GL12.GL_CLAMP_TO_EDGE);
        GL45.glTextureParameteri(id, GL11.GL_TEXTURE_WRAP_T, GL12.GL_CLAMP_TO_EDGE);
        return id;
    }

    private static int framebuffer(int texture) {
        int id = GL45.glCreateFramebuffers();
        GL45.glNamedFramebufferTexture(id, GL30.GL_COLOR_ATTACHMENT0, texture, 0);
        if (GL45.glCheckNamedFramebufferStatus(id, GL30.GL_FRAMEBUFFER) != GL30.GL_FRAMEBUFFER_COMPLETE) {
            throw new IllegalStateException("post framebuffer incomplete");
        }
        return id;
    }

    private static Program program(String fragment) {
        int vertex = compile(GL20.GL_VERTEX_SHADER, source("fullscreen.vsh"), "fullscreen.vsh");
        int frag = compile(GL20.GL_FRAGMENT_SHADER, source(fragment), fragment);
        int id = GL20.glCreateProgram();
        GL20.glAttachShader(id, vertex);
        GL20.glAttachShader(id, frag);
        GL20.glLinkProgram(id);
        if (GL20.glGetProgrami(id, GL20.GL_LINK_STATUS) == 0) {
            throw new IllegalStateException("link " + fragment + ": " + GL20.glGetProgramInfoLog(id));
        }
        GL20.glDeleteShader(vertex);
        GL20.glDeleteShader(frag);
        return new Program(id);
    }

    private static int compile(int type, String source, String name) {
        int id = GL20.glCreateShader(type);
        GL20.glShaderSource(id, source);
        GL20.glCompileShader(id);
        if (GL20.glGetShaderi(id, GL20.GL_COMPILE_STATUS) == 0) {
            throw new IllegalStateException("compile " + name + ": " + GL20.glGetShaderInfoLog(id));
        }
        return id;
    }

    private static String source(String name) {
        String path = "assets/" + PioneersRenderer.ID + "/shaders/post/" + name;
        try (InputStream in = PostProcessor.class.getClassLoader().getResourceAsStream(path)) {
            if (in == null) throw new IOException("missing " + path);
            return new String(in.readAllBytes(), StandardCharsets.UTF_8);
        } catch (IOException e) {
            throw new IllegalStateException(e);
        }
    }

    private static void releaseTargets() {
        if (sceneTexture != 0) GL11.glDeleteTextures(sceneTexture);
        sceneTexture = 0;
        for (int i = 0; i < LEVELS; i++) {
            if (BLOOM_TEXTURE[i] != 0) GL11.glDeleteTextures(BLOOM_TEXTURE[i]);
            if (BLOOM_FBO[i] != 0) GL30.glDeleteFramebuffers(BLOOM_FBO[i]);
            BLOOM_TEXTURE[i] = BLOOM_FBO[i] = 0;
        }
        if (raysTexture != 0) GL11.glDeleteTextures(raysTexture);
        if (raysFbo != 0) GL30.glDeleteFramebuffers(raysFbo);
        raysTexture = raysFbo = 0;
    }

    private static void release() {
        releaseTargets();
        width = height = 0;
    }
}

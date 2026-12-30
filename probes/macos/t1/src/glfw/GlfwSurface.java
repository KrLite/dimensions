import java.awt.*;
import java.awt.geom.Area;
import java.awt.geom.RoundRectangle2D;
import java.awt.image.BufferedImage;
import java.awt.image.DataBufferInt;
import java.nio.IntBuffer;
import org.lwjgl.BufferUtils;
import static org.lwjgl.opengl.GL32C.*;

/** One small cached HUD texture. The scene and captured pointer stay on the GPU. */
final class GlfwSurface {
    private final BufferedImage hud = new BufferedImage(860, 96, BufferedImage.TYPE_INT_ARGB);
    private final IntBuffer pixels = BufferUtils.createIntBuffer(hud.getWidth() * hud.getHeight());
    private final long nativeWindow;
    private int texture, program, size, pointer, pulse;
    private static native void present(long window, IntBuffer pixels, float x, float y, float position);
    boolean dirty = true;

    GlfwSurface(long nativeWindow) {
        this.nativeWindow = nativeWindow;
        if (nativeWindow != 0) {
            return;
        }
        texture = glGenTextures();
        program = glCreateProgram();
        shader(GL_VERTEX_SHADER, """
            #version 150
            out vec2 uv;
            void main() {
                vec2 p = vec2((gl_VertexID << 1) & 2, gl_VertexID & 2);
                uv = vec2(p.x, 1.0 - p.y);
                gl_Position = vec4(p * 2.0 - 1.0, 0, 1);
            }
            """);
        shader(GL_FRAGMENT_SHADER, """
            #version 150
            in vec2 uv;
            uniform sampler2D hud;
            uniform vec2 size, pointer;
            uniform float pulse;
            out vec4 color;
            void main() {
                vec2 p = uv * size;
                vec2 d = abs(pointer-p);
                if (max(d.x,d.y)<7.0 && min(d.x,d.y)<1.5) { color=vec4(1); return; }
                vec2 st = vec2(p.x-size.x/2.0+430.0,p.y);
                if (p.y < 52.0) {
                    if (size.x-p.x < 154.0) st.x=p.x-size.x+860.0;
                    else if (abs(st.x-430.0)>128.0) st.x=0.0;
                    color=texture(hud,st/vec2(860,96)); return;
                }
                if(p.y >= size.y-44.0) {
                    color=texture(hud,vec2(st.x,96.0+p.y-size.y)/vec2(860,96)); return;
                }
                float radius=length(p-vec2(size.x*0.5+sin(pulse)*size.x*0.21,size.y*0.5));
                color=mix(vec4(.085,.113,.16,1),vec4(.36,.77,.98,1),1.0-smoothstep(15.,17.,radius));
            }
            """);
        glLinkProgram(program);
        if (glGetProgrami(program, GL_LINK_STATUS) == 0) throw new IllegalStateException(glGetProgramInfoLog(program));
        glUseProgram(program);
        glBindVertexArray(glGenVertexArrays());
        size = glGetUniformLocation(program, "size");
        pointer = glGetUniformLocation(program, "pointer");
        pulse = glGetUniformLocation(program, "pulse");
        glBindTexture(GL_TEXTURE_2D, texture);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_LINEAR);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE);
        glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA8, 860, 96, 0, GL_BGRA, GL_UNSIGNED_BYTE, 0L);
    }

    private void shader(int kind, String source) {
        int part = glCreateShader(kind);
        glShaderSource(part, source);
        glCompileShader(part);
        if (glGetShaderi(part, GL_COMPILE_STATUS) == 0) throw new IllegalStateException(glGetShaderInfoLog(part));
        glAttachShader(program, part);
        glDeleteShader(part);
    }

    private static void text(Graphics2D g, String title, int center, int y) {
        g.drawString(title, center - g.getFontMetrics().stringWidth(title) / 2, y);
    }

    private void update(GameInput input, boolean connected, boolean fullscreen) {
        Graphics2D g = hud.createGraphics();
        g.setRenderingHint(RenderingHints.KEY_ANTIALIASING, RenderingHints.VALUE_ANTIALIAS_ON);
        g.setColor(new Color(0x202936));
        g.fillRect(0, 0, 860, 96);
        g.setFont(new Font(Font.SANS_SERIF, Font.BOLD, 14));
        if (connected) {
            for (int i = 0; i < 2; i++) {
                int x = i == 0 ? 305 : 467, w = i == 0 ? 160 : 88;
                Area tab = new Area(new RoundRectangle2D.Double(x, 7, w, 38, 38, 38));
                tab.add(new Area(new RoundRectangle2D.Double(i == 0 ? 430 : x, 7, 35, 38, 12, 12)));
                g.setColor(new Color(i == 0 ? 0x354354 : 0x9cd9ff));
                g.fill(tab);
                g.setColor(i == 0 ? Color.WHITE : Color.BLACK);
                text(g, i == 0 ? "Return to Launcher" : "Game", x + w / 2, 31);
            }
        } else {
            g.setColor(Color.LIGHT_GRAY);
            text(g, "Independent window", 430, 31);
        }
        g.setColor(Color.WHITE);
        text(g, fullscreen ? "Exit full screen" : "Full screen", 780, 31);
        g.setFont(new Font(Font.SANS_SERIF, Font.PLAIN, 14));
        text(g, (input.paused ? "Paused   Click to resume" : connected ? "Esc to pause   F6 to return" : "Esc to pause")
            + (input.captured ? "     Captured" : "     Released") + "     Inputs " + input.inputs
            + "     Held " + input.heldCount() + "     R to recreate", 430, 79);
        g.dispose();
        pixels.clear().put(((DataBufferInt)hud.getRaster().getDataBuffer()).getData()).flip();
        if (nativeWindow == 0) glTexSubImage2D(GL_TEXTURE_2D, 0, 0, 0, 860, 96, GL_BGRA, GL_UNSIGNED_BYTE, pixels);
        dirty = false;
    }

    void draw(GameInput input, boolean connected, boolean fullscreen, float time) {
        boolean refresh = dirty;
        if (refresh) update(input, connected, fullscreen);
        if (nativeWindow != 0) {
            present(nativeWindow, refresh ? pixels : null, input.captured ? input.width / 2f : -12,
                input.captured ? input.height / 2f : -12, (float)Math.sin(time));
            return;
        }
        glUniform2f(size, input.width, input.height);
        glUniform2f(pointer, input.captured ? input.width / 2f : -10, input.captured ? input.height / 2f : -10);
        glUniform1f(pulse, time);
        glDrawArrays(GL_TRIANGLES, 0, 3);
    }
}

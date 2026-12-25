package ch.bergturbenthal.raoa.viewer.interfaces;

import ch.bergturbenthal.raoa.viewer.properties.ViewerProperties;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.fasterxml.jackson.databind.node.ArrayNode;
import com.fasterxml.jackson.databind.node.ObjectNode;
import jakarta.servlet.http.HttpServletRequest;
import java.awt.Color;
import java.awt.Graphics2D;
import java.awt.image.BufferedImage;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.UncheckedIOException;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Optional;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.TimeUnit;
import java.util.regex.Pattern;
import javax.imageio.ImageIO;
import lombok.extern.slf4j.Slf4j;
import org.springframework.core.io.ClassPathResource;
import org.springframework.http.CacheControl;
import org.springframework.http.MediaType;
import org.springframework.http.ResponseEntity;
import org.springframework.web.bind.annotation.GetMapping;
import org.springframework.web.bind.annotation.PathVariable;
import org.springframework.web.bind.annotation.RestController;

/**
 * The web app manifest and the app icons of the new client, per instance: several instances installed on one phone must
 * not look the same. Name, short name (under the icon) and color come from {@code raoa.viewer.app}; without a setting
 * the color is derived from the host name and the host name is added to the name. The icon is the white glyph
 * ({@code app-icon/glyph-<size>.png}, transparent where the color shows through) on the color of the instance. Takes
 * precedence over the static {@code manifest-yew.json} of the client, which stays for the development server.
 */
@Slf4j
@RestController
public class AppManifestController {
    static final List<Integer> ICON_SIZES = List.of(72, 96, 128, 144, 152, 192, 384, 512);
    private static final Pattern COLOR = Pattern.compile("#[0-9a-fA-F]{6}");
    private static final MediaType MANIFEST_TYPE = MediaType.parseMediaType("application/manifest+json");
    private final ViewerProperties viewerProperties;
    private final ObjectMapper objectMapper = new ObjectMapper();
    private final Map<String, byte[]> icons = new ConcurrentHashMap<>();

    public AppManifestController(final ViewerProperties viewerProperties) {
        this.viewerProperties = viewerProperties;
        final String color = viewerProperties.getApp().getColor();
        if (color != null && !color.isBlank() && !COLOR.matcher(color.trim()).matches())
            log.warn("raoa.viewer.app.color '{}' is no color like #1976d2, the color is taken from the host name",
                    color);
    }

    @GetMapping("/next/manifest-yew.json")
    public ResponseEntity<byte[]> manifest(final HttpServletRequest request) throws IOException {
        final ObjectNode manifest;
        try (InputStream in = new ClassPathResource("resources/next/manifest-yew.json").getInputStream()) {
            manifest = (ObjectNode) objectMapper.readTree(in);
        }
        final String host = request.getServerName();
        final ViewerProperties.App app = viewerProperties.getApp();
        manifest.put("name", given(app.getName()).orElseGet(() -> manifest.path("name").asText() + " (" + host + ")"));
        given(app.getShortName()).ifPresent(shortName -> manifest.put("short_name", shortName));
        manifest.put("theme_color", colorOf(host));
        final ArrayNode iconList = manifest.putArray("icons");
        for (final int size : ICON_SIZES) {
            iconList.addObject().put("src", "app-icon-" + size + ".png").put("sizes", size + "x" + size)
                    .put("type", "image/png").put("purpose", "any maskable");
        }
        return ResponseEntity.ok().contentType(MANIFEST_TYPE).cacheControl(CacheControl.noCache())
                .body(objectMapper.writeValueAsBytes(manifest));
    }

    @GetMapping("/next/app-icon-{size}.png")
    public ResponseEntity<byte[]> icon(@PathVariable("size") final int size, final HttpServletRequest request) {
        if (!ICON_SIZES.contains(size))
            return ResponseEntity.notFound().build();
        final String color = colorOf(request.getServerName());
        final byte[] png = icons.computeIfAbsent(size + color, key -> render(size, Color.decode(color)));
        return ResponseEntity.ok().contentType(MediaType.IMAGE_PNG).cacheControl(CacheControl.maxAge(1, TimeUnit.HOURS))
                .body(png);
    }

    /** The configured color, or one derived from the host name (the same host gets the same color every time). */
    String colorOf(final String host) {
        final Optional<String> configured = given(viewerProperties.getApp().getColor()).map(String::trim)
                .filter(color -> COLOR.matcher(color).matches());
        return configured.orElseGet(() -> hostColor(host)).toLowerCase(Locale.ROOT);
    }

    /** A hue from the host name, dark enough for the white glyph. */
    static String hostColor(final String host) {
        final float hue = Math.floorMod(host.toLowerCase(Locale.ROOT).hashCode(), 360) / 360f;
        return String.format(Locale.ROOT, "#%06x", Color.HSBtoRGB(hue, 0.75f, 0.62f) & 0xffffff);
    }

    private static Optional<String> given(final String value) {
        return Optional.ofNullable(value).filter(text -> !text.isBlank());
    }

    private static byte[] render(final int size, final Color color) {
        try (InputStream in = new ClassPathResource("app-icon/glyph-" + size + ".png").getInputStream()) {
            final BufferedImage glyph = ImageIO.read(in);
            final BufferedImage icon = new BufferedImage(size, size, BufferedImage.TYPE_INT_RGB);
            final Graphics2D graphics = icon.createGraphics();
            try {
                graphics.setColor(color);
                graphics.fillRect(0, 0, size, size);
                graphics.drawImage(glyph, 0, 0, size, size, null);
            } finally {
                graphics.dispose();
            }
            final ByteArrayOutputStream out = new ByteArrayOutputStream();
            ImageIO.write(icon, "png", out);
            return out.toByteArray();
        } catch (final IOException e) {
            throw new UncheckedIOException("cannot render the app icon of size " + size, e);
        }
    }
}

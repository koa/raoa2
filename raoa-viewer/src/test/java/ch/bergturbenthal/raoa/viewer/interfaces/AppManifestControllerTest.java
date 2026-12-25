package ch.bergturbenthal.raoa.viewer.interfaces;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotEquals;
import static org.junit.jupiter.api.Assertions.assertTrue;
import static org.springframework.test.web.servlet.request.MockMvcRequestBuilders.get;
import static org.springframework.test.web.servlet.result.MockMvcResultMatchers.content;
import static org.springframework.test.web.servlet.result.MockMvcResultMatchers.status;

import ch.bergturbenthal.raoa.viewer.properties.ViewerProperties;
import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.fasterxml.jackson.databind.node.ObjectNode;
import java.awt.image.BufferedImage;
import java.io.ByteArrayInputStream;
import java.io.InputStream;
import java.util.Set;
import javax.imageio.ImageIO;
import org.junit.jupiter.api.Test;
import org.springframework.core.io.ClassPathResource;
import org.springframework.http.ResponseEntity;
import org.springframework.mock.web.MockHttpServletRequest;
import org.springframework.test.web.servlet.MockMvc;
import org.springframework.test.web.servlet.setup.MockMvcBuilders;

class AppManifestControllerTest {
    private static MockHttpServletRequest from(final String host) {
        final MockHttpServletRequest request = new MockHttpServletRequest("GET", "/next/manifest-yew.json");
        request.setServerName(host);
        return request;
    }

    private static JsonNode manifest(final ViewerProperties properties, final String host) throws Exception {
        final ResponseEntity<byte[]> response = new AppManifestController(properties).manifest(from(host));
        assertEquals("application/manifest+json", response.getHeaders().getContentType().toString());
        return new ObjectMapper().readTree(response.getBody());
    }

    private static BufferedImage icon(final ViewerProperties properties, final int size, final String host)
            throws Exception {
        final ResponseEntity<byte[]> response = new AppManifestController(properties).icon(size, from(host));
        assertEquals(200, response.getStatusCode().value());
        return ImageIO.read(new ByteArrayInputStream(response.getBody()));
    }

    @Test
    void theConfiguredNameAndColorAreInTheManifest() throws Exception {
        final ViewerProperties properties = new ViewerProperties();
        properties.getApp().setName("Teamkönig Photos Lastwagen");
        properties.getApp().setShortName("LKW Photos");
        properties.getApp().setColor("#2E7D32");
        final JsonNode manifest = manifest(properties, "photos.lkw.teamkoenig.ch");
        assertEquals("Teamkönig Photos Lastwagen", manifest.get("name").asText());
        assertEquals("LKW Photos", manifest.get("short_name").asText());
        assertEquals("#2e7d32", manifest.get("theme_color").asText());
        // the rest of the client's manifest stays as it is (the share target above all)
        final ObjectNode original;
        try (InputStream in = new ClassPathResource("resources/next/manifest-yew.json").getInputStream()) {
            original = (ObjectNode) new ObjectMapper().readTree(in);
        }
        original.properties().forEach(field -> {
            if (!Set.of("name", "short_name", "theme_color", "icons").contains(field.getKey()))
                assertEquals(field.getValue(), manifest.get(field.getKey()), field.getKey());
        });
        assertEquals(AppManifestController.ICON_SIZES.size(), manifest.get("icons").size());
        assertEquals("app-icon-512.png", manifest.at("/icons/7/src").asText());
    }

    @Test
    void withoutSettingsTwoInstancesStillDiffer() throws Exception {
        final ViewerProperties properties = new ViewerProperties();
        final JsonNode central = manifest(properties, "photos.teamkoenig.ch");
        final JsonNode mobile = manifest(properties, "photos.lkw.teamkoenig.ch");
        assertTrue(central.get("name").asText().endsWith("(photos.teamkoenig.ch)"), central.get("name").asText());
        assertNotEquals(central.get("name"), mobile.get("name"));
        assertNotEquals(central.get("theme_color"), mobile.get("theme_color"));
        assertEquals(manifest(properties, "photos.teamkoenig.ch").get("theme_color"), central.get("theme_color"));
    }

    @Test
    void anInvalidColorFallsBackToTheHostColor() throws Exception {
        final ViewerProperties properties = new ViewerProperties();
        properties.getApp().setColor("green");
        assertEquals(AppManifestController.hostColor("photos.teamkoenig.ch"),
                manifest(properties, "photos.teamkoenig.ch").get("theme_color").asText());
    }

    @Test
    void theIconIsTheWhiteGlyphOnTheColorOfTheInstance() throws Exception {
        final ViewerProperties properties = new ViewerProperties();
        properties.getApp().setColor("#b3261e");
        for (final int size : AppManifestController.ICON_SIZES) {
            final BufferedImage image = icon(properties, size, "photos.teamkoenig.ch");
            assertEquals(size, image.getWidth());
            assertEquals(size, image.getHeight());
            // corner: background; the camera body left of the lens: white; the centre of the hub: white
            assertEquals(0xb3261e, image.getRGB(2, 2) & 0xffffff, "corner of " + size);
            assertEquals(0xffffff, image.getRGB(size * 130 / 512, size * 300 / 512) & 0xffffff, "body of " + size);
            assertEquals(0xffffff, image.getRGB(size / 2, size * 272 / 512) & 0xffffff, "hub of " + size);
            // inside the lens between hub and ring the background shows through
            assertEquals(0xb3261e, image.getRGB(size / 2, size * 232 / 512) & 0xffffff, "lens of " + size);
        }
    }

    @Test
    void theAddressesReachTheController() throws Exception {
        final MockMvc mvc = MockMvcBuilders.standaloneSetup(new AppManifestController(new ViewerProperties())).build();
        mvc.perform(get("/next/app-icon-192.png")).andExpect(status().isOk())
                .andExpect(content().contentType("image/png"));
        mvc.perform(get("/next/app-icon-100.png")).andExpect(status().isNotFound());
        mvc.perform(get("/next/manifest-yew.json")).andExpect(status().isOk())
                .andExpect(content().contentType("application/manifest+json"));
    }

    @Test
    void anUnknownSizeIsNotFound() {
        final ResponseEntity<byte[]> response = new AppManifestController(new ViewerProperties()).icon(100,
                from("photos.teamkoenig.ch"));
        assertEquals(404, response.getStatusCode().value());
    }
}

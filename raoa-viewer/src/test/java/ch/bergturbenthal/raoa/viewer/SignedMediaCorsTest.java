package ch.bergturbenthal.raoa.viewer;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.util.List;
import org.junit.jupiter.api.Test;
import org.springframework.mock.web.MockHttpServletRequest;
import org.springframework.web.cors.CorsConfiguration;
import org.springframework.web.cors.CorsConfigurationSource;

class SignedMediaCorsTest {
    private static CorsConfiguration configFor(final String path) {
        final CorsConfigurationSource source = new ResourceServerConfig(null, null).corsConfigurationSource();
        return source.getCorsConfiguration(new MockHttpServletRequest("GET", path));
    }

    @Test
    void signedPhotosAndVideosMayBeReadFromAnyOrigin() {
        for (final String kind : List.of("thumbnail", "videothumbnail")) {
            final CorsConfiguration config = configFor("/rest/album/c26d7c78-748b-4a9c-86ac-e80c954d5225/abc/" + kind);
            assertNotNull(config);
            assertEquals("https://www.gstatic.com", config.checkOrigin("https://www.gstatic.com"));
            assertTrue(config.getExposedHeaders().contains("Content-Range"));
            assertTrue(!Boolean.TRUE.equals(config.getAllowCredentials()), "no credentials for another origin");
        }
    }

    @Test
    void everythingElseStaysClosedToForeignOrigins() {
        for (final String path : List.of("/rest/album/c26d7c78-748b-4a9c-86ac-e80c954d5225/abc/original", "/graphql",
                "/rest/album-download/c26d7c78-748b-4a9c-86ac-e80c954d5225")) {
            final CorsConfiguration config = configFor(path);
            assertNotNull(config);
            assertEquals(null, config.checkOrigin("https://www.gstatic.com"), path);
            assertEquals("http://localhost:4200", config.checkOrigin("http://localhost:4200"), path);
        }
    }
}

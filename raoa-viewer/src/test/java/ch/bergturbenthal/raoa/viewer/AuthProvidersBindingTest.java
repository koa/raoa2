package ch.bergturbenthal.raoa.viewer;

import ch.bergturbenthal.raoa.viewer.properties.ViewerProperties;
import org.junit.jupiter.api.Test;
import org.springframework.boot.context.properties.bind.Binder;
import org.springframework.boot.context.properties.source.MapConfigurationPropertySource;

import java.util.Map;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertTrue;

class AuthProvidersBindingTest {
    @Test
    void bindsTheProvidersFromTheConfiguration() {
        final Binder binder = new Binder(new MapConfigurationPropertySource(Map.of(
                "raoa.viewer.auth-providers[0].issuer", "https://login.example.org",
                "raoa.viewer.auth-providers[0].audience", "viewer-client", "raoa.viewer.auth-providers[0].jwk-set-uri",
                "https://login.example.org/.well-known/jwks.json")));
        final ViewerProperties properties = binder.bind("raoa.viewer", ViewerProperties.class).get();
        assertEquals(1, properties.getAuthProviders().size());
        assertEquals("https://login.example.org", properties.getAuthProviders().get(0).getIssuer());
        assertEquals("viewer-client", properties.getAuthProviders().get(0).getAudience());
        assertEquals("https://login.example.org/.well-known/jwks.json",
                properties.getAuthProviders().get(0).getJwkSetUri());
    }

    @Test
    void hasNoOtherProviderByDefault() {
        final Binder binder = new Binder(new MapConfigurationPropertySource(Map.of()));
        final ViewerProperties properties = binder.bindOrCreate("raoa.viewer", ViewerProperties.class);
        assertTrue(properties.getAuthProviders().isEmpty());
    }
}

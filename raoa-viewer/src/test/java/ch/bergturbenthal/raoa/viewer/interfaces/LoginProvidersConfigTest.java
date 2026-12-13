package ch.bergturbenthal.raoa.viewer.interfaces;

import static org.junit.jupiter.api.Assertions.assertEquals;

import ch.bergturbenthal.raoa.viewer.properties.ViewerProperties;
import org.junit.jupiter.api.Test;

class LoginProvidersConfigTest {
    @Test
    void googleIsTheOnlyProviderByDefault() {
        final ViewerProperties properties = new ViewerProperties();
        properties.getClientProperties().setGoogleClientId("g-id");
        final ViewController.ClientConfig config = new ViewController(properties).clientProperties();
        assertEquals("g-id", config.getGoogleClientId());
        assertEquals(1, config.getLoginProviders().size());
        assertEquals("google", config.getLoginProviders().get(0).getId());
        assertEquals("google", config.getLoginProviders().get(0).getKind());
    }

    @Test
    void furtherProvidersAreListedWithTitleAndClientId() {
        final ViewerProperties properties = new ViewerProperties();
        final ViewerProperties.AuthProvider pocket = new ViewerProperties.AuthProvider();
        pocket.setIssuer("https://login.example.org");
        pocket.setAudience("pocket-client");
        final ViewerProperties.AuthProvider named = new ViewerProperties.AuthProvider();
        named.setIssuer("https://other.example.org/realm");
        named.setTitle("Other");
        named.setAudience("other-client");
        properties.getAuthProviders().put("a", pocket);
        properties.getAuthProviders().put("b", named);
        final var providers = new ViewController(properties).clientProperties().getLoginProviders();
        assertEquals(3, providers.size());
        assertEquals("login-example-org", providers.get(1).getId());
        assertEquals("login.example.org", providers.get(1).getTitle());
        assertEquals("pocket-client", providers.get(1).getClientId());
        assertEquals("Other", providers.get(2).getTitle());
        assertEquals("oidc", providers.get(2).getKind());
        assertEquals("https://other.example.org/realm", providers.get(2).getIssuer());
    }
}

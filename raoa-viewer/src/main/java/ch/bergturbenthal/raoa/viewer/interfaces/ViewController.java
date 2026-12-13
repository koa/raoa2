package ch.bergturbenthal.raoa.viewer.interfaces;

import ch.bergturbenthal.raoa.viewer.properties.ViewerProperties;
import java.util.ArrayList;
import java.util.List;
import lombok.Value;
import org.springframework.http.CacheControl;
import org.springframework.http.MediaType;
import org.springframework.http.ResponseEntity;
import org.springframework.stereotype.Controller;
import org.springframework.web.bind.annotation.GetMapping;
import org.springframework.web.bind.annotation.RequestMapping;
import org.springframework.web.bind.annotation.ResponseBody;

@Controller
public class ViewController {
    private final ViewerProperties viewerProperties;

    public ViewController(final ViewerProperties viewerProperties) {
        this.viewerProperties = viewerProperties;
    }

    /**
     * The pages of the classic client. The new client is served under /next/ (see NextClientConfig); which of the two a
     * user gets is decided in the browser (localStorage "raoa.ui", start script of both index pages).
     */
    @RequestMapping({ "/", "/album", "/album/{id}", "/album/{id}/manage", "/album/{id}/media/{imageId}",
            "/requestAccess", "/admin/{page}", "/manage-users", "/manage-users/user/{id}", "/manage-teams",
            "/manage-teams/{id}", "/process-pending-requests", "/presentation", "/sync", "/import", "/login",
            "/welcome", "/svps" })
    public String index() {
        return "forward:/index.html";
    }

    /** The new client needs the slash at the end for its base address. */
    @GetMapping("/next")
    public String next() {
        return "redirect:/next/";
    }

    /** Spring's resource handler refuses the empty path of /next/, so the index is named here. */
    @GetMapping("/next/")
    public String nextRoot() {
        return "forward:/next/index.html";
    }

    /** The UI for users who have not chosen one yet: the start script of the classic client reads it. */
    @GetMapping("/ui-default.js")
    public ResponseEntity<String> defaultUi() {
        return ResponseEntity.ok().contentType(MediaType.parseMediaType("text/javascript"))
                .cacheControl(CacheControl.noCache())
                .body("window.raoaDefaultUi = \"" + (viewerProperties.isNewUi() ? "next" : "classic") + "\";\n");
    }

    @RequestMapping("/config")
    @ResponseBody
    public ClientConfig clientProperties() {
        final List<LoginProvider> providers = new ArrayList<>();
        final String googleClientId = viewerProperties.getClientProperties().getGoogleClientId();
        providers.add(new LoginProvider("google", "Google", "google", "https://accounts.google.com", googleClientId));
        for (final ViewerProperties.AuthProvider provider : viewerProperties.getAuthProviders().values()) {
            providers.add(new LoginProvider(providerId(provider.getIssuer()), titleOf(provider), "oidc",
                    provider.getIssuer(), provider.getAudience()));
        }
        return new ClientConfig(googleClientId, providers);
    }

    static String providerId(final String issuer) {
        return issuer.replaceFirst("^https?://", "").replaceAll("[^A-Za-z0-9]+", "-").replaceAll("^-|-$", "");
    }

    private static String titleOf(final ViewerProperties.AuthProvider provider) {
        if (provider.getTitle() != null && !provider.getTitle().isBlank()) {
            return provider.getTitle();
        }
        return provider.getIssuer().replaceFirst("^https?://", "").replaceFirst("/.*$", "");
    }

    /** googleClientId stays for the older clients, loginProviders lists every identity provider the user can choose. */
    @Value
    public static class ClientConfig {
        String googleClientId;
        List<LoginProvider> loginProviders;
    }

    @Value
    public static class LoginProvider {
        String id;
        String title;
        /** how the client signs in: google (Google Identity Services) or oidc (redirect with the authorization code) */
        String kind;
        String issuer;
        String clientId;
    }
}

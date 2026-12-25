package ch.bergturbenthal.raoa.viewer.properties;

import java.io.File;
import java.util.ArrayList;
import java.util.List;
import java.time.Duration;
import lombok.Data;
import org.springframework.boot.context.properties.ConfigurationProperties;

@ConfigurationProperties(prefix = "raoa.viewer")
@Data
public class ViewerProperties {
    private boolean newUi = true;
    private ClientProperties clientProperties = new ClientProperties();
    /** Identity providers besides Google whose tokens are accepted (see AuthProvidersConfig). */
    private List<AuthProvider> authProviders = new ArrayList<>();
    /** secret for signed media links, has to be the same on all instances (see MediaUrlSigner) */
    private String mediaUrlSecret;
    /** how long a signed media link stays valid */
    private Duration mediaUrlValidity = Duration.ofHours(6);
    /**
     * Whether the git server searches deltas when it builds a pack for a clone or fetch (JGit "Getting sizes" and
     * "Compressing objects"). The photos and videos are compressed already, so the search finds nothing and only reads
     * the whole repository once more; existing deltas are still reused.
     */
    private boolean gitDeltaCompression = false;
    /** Development only (profile "local"): public key (x509, pem) that signs the accepted JWTs, see LocalJwtConfig. */
    private File localJwtPublicKey;
    /** How the installed app of this instance is named and colored (see AppManifestController). */
    private App app = new App();

    @Data
    public static class AuthProvider {
        /** value of the claim "iss" in the tokens, for example https://login.example.org */
        private String issuer;
        /** name on the login button; empty: the host name of the issuer */
        private String title;
        /** where the keys come from; empty: found through the discovery document of the issuer */
        private String jwkSetUri;
        /** client id of the viewer at this provider, only tokens for it are accepted (empty: no check) */
        private String audience;
    }

    @Data
    public static class App {
        /** full name of the installed app; empty: the name of the client with the host name */
        private String name;
        /** name under the icon on the phone; empty: the one of the client */
        private String shortName;
        /** background of the icon and color of the title bar, like #1976d2; empty: derived from the host name */
        private String color;
    }

    @Data
    public static class ClientProperties {
        private String googleClientId;
    }
}

package ch.bergturbenthal.raoa.viewer.properties;

import java.io.File;
import java.util.Map;
import java.util.TreeMap;
import java.time.Duration;
import lombok.Data;
import org.springframework.boot.context.properties.ConfigurationProperties;

@ConfigurationProperties(prefix = "raoa.viewer")
@Data
public class ViewerProperties {
    private boolean newUi = false;
    private ClientProperties clientProperties = new ClientProperties();
    /**
     * Identity providers besides Google whose tokens are accepted (see AuthProvidersConfig), by a name of your choice.
     * A map, not a list: the keys of a Kubernetes ConfigMap must not contain brackets (auth-providers[0]).
     */
    private Map<String, AuthProvider> authProviders = new TreeMap<>();
    /** secret for signed media links, has to be the same on all instances (see MediaUrlSigner) */
    private String mediaUrlSecret;
    /** how long a signed media link stays valid */
    private Duration mediaUrlValidity = Duration.ofHours(6);
    /** Development only (profile "local"): public key (x509, pem) that signs the accepted JWTs, see LocalJwtConfig. */
    private File localJwtPublicKey;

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
    public static class ClientProperties {
        private String googleClientId;
    }
}

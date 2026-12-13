package ch.bergturbenthal.raoa.viewer.properties;

import java.io.File;
import java.time.Duration;
import lombok.Data;
import org.springframework.boot.context.properties.ConfigurationProperties;

@ConfigurationProperties(prefix = "raoa.viewer")
@Data
public class ViewerProperties {
    private boolean newUi = false;
    private ClientProperties clientProperties = new ClientProperties();
    /** secret for signed media links, has to be the same on all instances (see MediaUrlSigner) */
    private String mediaUrlSecret;
    /** how long a signed media link stays valid */
    private Duration mediaUrlValidity = Duration.ofHours(6);
    /** Development only (profile "local"): public key (x509, pem) that signs the accepted JWTs, see LocalJwtConfig. */
    private File localJwtPublicKey;

    @Data
    public static class ClientProperties {
        private String googleClientId;
    }
}

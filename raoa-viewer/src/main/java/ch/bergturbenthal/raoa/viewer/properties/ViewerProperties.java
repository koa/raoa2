package ch.bergturbenthal.raoa.viewer.properties;

import java.io.File;
import java.time.Duration;
import java.io.IOException;
import java.util.Collections;
import java.util.Map;
import lombok.Data;
import org.springframework.boot.context.properties.ConfigurationProperties;
import org.springframework.util.unit.DataSize;

@ConfigurationProperties(prefix = "raoa.viewer")
@Data
public class ViewerProperties {
    private File dataDir;
    private String thumbnailerService = "raoa-thumbnailer";
    private int concurrentThumbnailers = 40;
    private DataSize defaultCacheSize = DataSize.ofMegabytes(100);
    private Map<String, DataSize> cacheSize = Collections.emptyMap();
    private boolean enableAuthentication = true;
    private ClientProperties clientProperties = new ClientProperties();
    private boolean allowAlsoDebugging = false;
    private boolean newUi = false;
    /** secret for signed media links, has to be the same on all instances (see MediaUrlSigner) */
    private String mediaUrlSecret;
    /** how long a signed media link stays valid */
    private Duration mediaUrlValidity = Duration.ofHours(6);
    /** Development only (profile "local"): public key (x509, pem) that signs the accepted JWTs, see LocalJwtConfig. */
    private File localJwtPublicKey;

    public ViewerProperties() throws IOException {

        dataDir = File.createTempFile("data", "tmp");
        dataDir.delete();
    }

    @Data
    public static class ClientProperties {
        private String googleClientId;
    }
}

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
    /** Results of the driving competitions at menuitslagen.nl (timescoring), see TimescoringService. */
    private Timescoring timescoring = new Timescoring();

    /** Riders of the competitions of Swiss Equestrian, see FnchService. */
    private Fnch fnch = new Fnch();

    @Data
    public static class Fnch {
        /** where the riders are read from */
        private String baseUrl = "https://info.swiss-equestrian.ch";
        /** how often the source is asked again for an event whose riders are not final yet (per run of the server) */
        private Duration refreshInterval = Duration.ofDays(1);
        /** the riders are final when they did not change for this long (the results come days after the event) */
        private Duration stablePeriod = Duration.ofDays(14);
        /** pause before every request to the source (it answers too many requests with 429) */
        private Duration requestPause = Duration.ofMillis(500);
    }

    @Data
    public static class Timescoring {
        /** where the results are read from */
        private String baseUrl = "https://results.menuitslagen.nl";
        /** how often the server looks for new results while an event is running */
        private Duration refreshInterval = Duration.ofMinutes(10);
    }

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

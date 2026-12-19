package ch.bergturbenthal.raoa.viewer;

import ch.bergturbenthal.raoa.viewer.properties.ViewerProperties;
import java.util.HashMap;
import java.util.Map;
import java.util.Set;
import java.util.function.Supplier;
import org.springframework.context.annotation.Bean;
import org.springframework.context.annotation.Configuration;
import org.springframework.context.annotation.Profile;
import org.springframework.core.env.Environment;
import org.springframework.security.oauth2.jose.jws.SignatureAlgorithm;
import org.springframework.security.oauth2.jwt.JwtDecoder;
import org.springframework.security.oauth2.jwt.NimbusJwtDecoder;

/**
 * The identity providers whose tokens the viewer accepts: Google (client id and keys as before) and the ones in
 * {@code raoa.viewer.auth-providers}. Not in the profile "local", which has its own decoder (LocalJwtConfig, plus the
 * configured providers).
 */
@Configuration
@Profile("!local")
@lombok.extern.slf4j.Slf4j
public class AuthProvidersConfig {
    private static final String GOOGLE_ISSUER = "accounts.google.com";
    private static final String GOOGLE_KEYS = "https://www.googleapis.com/oauth2/v3/certs";

    @Bean
    JwtDecoder jwtDecoder(final ViewerProperties properties, final Environment environment) {
        final Map<String, Supplier<JwtDecoder>> decoders = new HashMap<>();
        final String googleKeys = environment.getProperty("spring.security.oauth2.resourceserver.jwt.jwk-set-uri",
                GOOGLE_KEYS);
        decoders.put(GOOGLE_ISSUER,
                MultiIssuerJwtDecoder.lazy(() -> MultiIssuerJwtDecoder.withChecks(
                        withAlgorithms(NimbusJwtDecoder.withJwkSetUri(googleKeys)), Set.of(GOOGLE_ISSUER),
                        properties.getClientProperties().getGoogleClientId())));
        addProviders(decoders, properties);
        return new MultiIssuerJwtDecoder(decoders);
    }

    /** Adds the decoders of {@code raoa.viewer.auth-providers}; also used by the profile "local". */
    static void addProviders(final Map<String, Supplier<JwtDecoder>> decoders, final ViewerProperties properties) {
        for (final ViewerProperties.AuthProvider provider : properties.getAuthProviders()) {
            final String issuer = MultiIssuerJwtDecoder.normalize(provider.getIssuer());
            if (decoders.containsKey(issuer)) {
                throw new IllegalStateException("Identity provider configured twice: " + provider.getIssuer());
            }
            decoders.put(issuer, MultiIssuerJwtDecoder.lazy(() -> {
                log.info("Set up the decoder for {}, keys from {}", provider.getIssuer(),
                        provider.getJwkSetUri() == null || provider.getJwkSetUri().isBlank() ? "the discovery document"
                                : provider.getJwkSetUri());
                final NimbusJwtDecoder.JwkSetUriJwtDecoderBuilder builder = provider.getJwkSetUri() == null
                        || provider.getJwkSetUri().isBlank() ? NimbusJwtDecoder.withIssuerLocation(provider.getIssuer())
                                : NimbusJwtDecoder.withJwkSetUri(provider.getJwkSetUri());
                return MultiIssuerJwtDecoder.withChecks(withAlgorithms(builder), Set.of(issuer),
                        provider.getAudience());
            }));
        }
    }

    private static NimbusJwtDecoder withAlgorithms(final NimbusJwtDecoder.JwkSetUriJwtDecoderBuilder builder) {
        // Google signs with RS256, other providers (for example PocketID) may use ES256
        return builder.jwsAlgorithms(algorithms -> {
            algorithms.add(SignatureAlgorithm.RS256);
            algorithms.add(SignatureAlgorithm.ES256);
        }).build();
    }
}

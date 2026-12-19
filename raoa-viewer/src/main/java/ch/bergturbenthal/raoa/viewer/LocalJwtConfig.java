package ch.bergturbenthal.raoa.viewer;

import ch.bergturbenthal.raoa.viewer.properties.ViewerProperties;
import java.io.File;
import java.io.FileInputStream;
import java.io.IOException;
import java.io.InputStream;
import java.util.HashMap;
import java.util.Map;
import java.util.function.Supplier;
import java.security.interfaces.RSAPublicKey;
import lombok.extern.slf4j.Slf4j;
import org.springframework.context.annotation.Bean;
import org.springframework.context.annotation.Configuration;
import org.springframework.context.annotation.Profile;
import org.springframework.security.converter.RsaKeyConverters;
import org.springframework.security.oauth2.jwt.JwtDecoder;
import org.springframework.security.oauth2.jwt.NimbusJwtDecoder;

/**
 * Development only (profile "local"): validates JWTs against a local public key instead of the Google JWKS, so tokens
 * can be signed locally without access to an identity provider. With {@code raoa.viewer.auth-providers} configured the
 * tokens of those providers are accepted as well (to try a real login against the local viewer).
 */
@Slf4j
@Configuration
@Profile("local")
public class LocalJwtConfig {
    @Bean
    JwtDecoder localJwtDecoder(final ViewerProperties properties) throws IOException {
        final File publicKeyFile = properties.getLocalJwtPublicKey();
        if (publicKeyFile == null) {
            throw new IllegalStateException("raoa.viewer.local-jwt-public-key is not configured");
        }
        try (InputStream in = new FileInputStream(publicKeyFile)) {
            final RSAPublicKey key = RsaKeyConverters.x509().convert(in);
            log.info("Using local JWT public key {} (modulus hash {})", publicKeyFile, key.getModulus().hashCode());
            final JwtDecoder local = NimbusJwtDecoder.withPublicKey(key).build();
            if (properties.getAuthProviders().isEmpty()) {
                return local;
            }
            // locally signed tokens (issuer Google) keep working, the configured providers are checked as in production
            final Map<String, Supplier<JwtDecoder>> decoders = new HashMap<>();
            decoders.put("accounts.google.com", () -> local);
            AuthProvidersConfig.addProviders(decoders, properties);
            return new MultiIssuerJwtDecoder(decoders);
        }
    }
}

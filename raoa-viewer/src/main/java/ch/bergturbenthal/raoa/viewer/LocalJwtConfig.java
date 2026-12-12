package ch.bergturbenthal.raoa.viewer;

import java.io.FileInputStream;
import java.io.IOException;
import java.io.InputStream;
import java.security.interfaces.RSAPublicKey;
import lombok.extern.slf4j.Slf4j;
import org.springframework.beans.factory.annotation.Value;
import org.springframework.context.annotation.Bean;
import org.springframework.context.annotation.Configuration;
import org.springframework.context.annotation.Profile;
import org.springframework.security.converter.RsaKeyConverters;
import org.springframework.security.oauth2.jwt.JwtDecoder;
import org.springframework.security.oauth2.jwt.NimbusJwtDecoder;

/**
 * Development only (profile "local"): validates JWTs against a local public key instead of the Google JWKS, so tokens
 * can be signed locally without access to an identity provider.
 */
@Slf4j
@Configuration
@Profile("local")
public class LocalJwtConfig {
    @Bean
    JwtDecoder localJwtDecoder(@Value("${raoa.local-jwt-public-key}") final String publicKeyFile) throws IOException {
        try (InputStream in = new FileInputStream(publicKeyFile)) {
            final RSAPublicKey key = RsaKeyConverters.x509().convert(in);
            log.info("Using local JWT public key {} (modulus hash {})", publicKeyFile, key.getModulus().hashCode());
            return NimbusJwtDecoder.withPublicKey(key).build();
        }
    }
}

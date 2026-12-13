package ch.bergturbenthal.raoa.viewer;

import com.nimbusds.jose.JWSAlgorithm;
import com.nimbusds.jose.JWSHeader;
import com.nimbusds.jose.crypto.RSASSASigner;
import com.nimbusds.jwt.JWTClaimsSet;
import com.nimbusds.jwt.SignedJWT;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;
import org.springframework.security.oauth2.jwt.Jwt;
import org.springframework.security.oauth2.jwt.JwtException;
import org.springframework.security.oauth2.jwt.NimbusJwtDecoder;

import java.security.KeyPair;
import java.security.KeyPairGenerator;
import java.security.interfaces.RSAPrivateKey;
import java.security.interfaces.RSAPublicKey;
import java.util.Date;
import java.util.Map;
import java.util.Set;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertThrows;

class MultiIssuerJwtDecoderTest {
    private KeyPair googleKeys;
    private KeyPair pocketKeys;
    private MultiIssuerJwtDecoder decoder;

    @BeforeEach
    void setUp() throws Exception {
        final KeyPairGenerator generator = KeyPairGenerator.getInstance("RSA");
        generator.initialize(2048);
        googleKeys = generator.generateKeyPair();
        pocketKeys = generator.generateKeyPair();
        decoder = new MultiIssuerJwtDecoder(Map.of("accounts.google.com",
                () -> MultiIssuerJwtDecoder.withChecks(
                        NimbusJwtDecoder.withPublicKey((RSAPublicKey) googleKeys.getPublic()).build(),
                        Set.of("accounts.google.com"), "google-client"),
                "login.example.org",
                () -> MultiIssuerJwtDecoder.withChecks(
                        NimbusJwtDecoder.withPublicKey((RSAPublicKey) pocketKeys.getPublic()).build(),
                        Set.of("login.example.org"), "pocket-client")));
    }

    private String token(final KeyPair keys, final String issuer, final String audience, final long validForMillis)
            throws Exception {
        final JWTClaimsSet claims = new JWTClaimsSet.Builder().issuer(issuer).subject("user-1").audience(audience)
                .expirationTime(new Date(System.currentTimeMillis() + validForMillis)).build();
        final SignedJWT jwt = new SignedJWT(new JWSHeader(JWSAlgorithm.RS256), claims);
        jwt.sign(new RSASSASigner((RSAPrivateKey) keys.getPrivate()));
        return jwt.serialize();
    }

    @Test
    void acceptsGoogleWithAndWithoutScheme() throws Exception {
        for (final String issuer : new String[] { "https://accounts.google.com", "accounts.google.com" }) {
            final Jwt jwt = decoder.decode(token(googleKeys, issuer, "google-client", 60_000));
            assertEquals("user-1", jwt.getSubject());
        }
    }

    @Test
    void acceptsTheOtherProvider() throws Exception {
        final Jwt jwt = decoder.decode(token(pocketKeys, "https://login.example.org", "pocket-client", 60_000));
        assertEquals("user-1", jwt.getSubject());
    }

    @Test
    void rejectsAnUnknownIssuer() throws Exception {
        assertThrows(JwtException.class,
                () -> decoder.decode(token(googleKeys, "https://evil.example.com", "google-client", 60_000)));
    }

    @Test
    void rejectsATokenForAnotherClient() throws Exception {
        assertThrows(JwtException.class,
                () -> decoder.decode(token(googleKeys, "https://accounts.google.com", "other-client", 60_000)));
        assertThrows(JwtException.class,
                () -> decoder.decode(token(pocketKeys, "https://login.example.org", "google-client", 60_000)));
    }

    @Test
    void rejectsAnExpiredToken() throws Exception {
        assertThrows(JwtException.class,
                () -> decoder.decode(token(pocketKeys, "https://login.example.org", "pocket-client", -120_000)));
    }

    @Test
    void rejectsAForeignKeyThatClaimsAnotherIssuer() throws Exception {
        // signed by the key of one provider, but claiming to come from the other one
        assertThrows(JwtException.class,
                () -> decoder.decode(token(pocketKeys, "https://accounts.google.com", "google-client", 60_000)));
    }

    @Test
    void rejectsGarbage() {
        assertThrows(JwtException.class, () -> decoder.decode("not a token"));
    }
}

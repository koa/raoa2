package ch.bergturbenthal.raoa.viewer;

import com.nimbusds.jwt.JWTParser;
import java.text.ParseException;
import java.util.Map;
import java.util.Set;
import java.util.function.Supplier;
import lombok.extern.slf4j.Slf4j;
import org.springframework.security.oauth2.core.DelegatingOAuth2TokenValidator;
import org.springframework.security.oauth2.core.OAuth2TokenValidator;
import org.springframework.security.oauth2.jwt.BadJwtException;
import org.springframework.security.oauth2.jwt.Jwt;
import org.springframework.security.oauth2.jwt.JwtClaimValidator;
import org.springframework.security.oauth2.jwt.JwtDecoder;
import org.springframework.security.oauth2.jwt.JwtException;
import org.springframework.security.oauth2.jwt.JwtTimestampValidator;
import org.springframework.security.oauth2.jwt.NimbusJwtDecoder;

/**
 * Accepts the tokens of several identity providers (Google and others): the issuer of the token selects the decoder of
 * the provider, which checks signature, expiry, issuer and audience. A token of an unknown issuer is rejected.
 */
@Slf4j
public class MultiIssuerJwtDecoder implements JwtDecoder {
    private final Map<String, Supplier<JwtDecoder>> decodersByIssuer;

    /**
     * @param decodersByIssuer
     *            decoder per issuer in the form of {@link #normalize(String)}
     */
    public MultiIssuerJwtDecoder(final Map<String, Supplier<JwtDecoder>> decodersByIssuer) {
        this.decodersByIssuer = Map.copyOf(decodersByIssuer);
    }

    /** The issuer without scheme and trailing slash: Google sends it both with and without "https://". */
    public static String normalize(final String issuer) {
        String result = issuer.trim();
        if (result.startsWith("https://")) {
            result = result.substring("https://".length());
        }
        while (result.endsWith("/")) {
            result = result.substring(0, result.length() - 1);
        }
        return result;
    }

    /** Adds the checks of a provider to a decoder: issuer (one of the given ones) and, if set, the audience. */
    public static JwtDecoder withChecks(final NimbusJwtDecoder decoder, final Set<String> issuers,
            final String audience) {
        final OAuth2TokenValidator<Jwt> issuerValidator = new JwtClaimValidator<Object>("iss",
                iss -> iss != null && issuers.contains(normalize(iss.toString())));
        final OAuth2TokenValidator<Jwt> validator;
        if (audience == null || audience.isBlank()) {
            validator = new DelegatingOAuth2TokenValidator<>(new JwtTimestampValidator(), issuerValidator);
        } else {
            final OAuth2TokenValidator<Jwt> audienceValidator = new JwtClaimValidator<java.util.List<String>>("aud",
                    aud -> aud != null && aud.contains(audience));
            validator = new DelegatingOAuth2TokenValidator<>(new JwtTimestampValidator(), issuerValidator,
                    audienceValidator);
        }
        decoder.setJwtValidator(validator);
        return decoder;
    }

    @Override
    public Jwt decode(final String token) throws JwtException {
        final String issuer;
        try {
            issuer = JWTParser.parse(token).getJWTClaimsSet().getIssuer();
        } catch (ParseException e) {
            throw new BadJwtException("The token cannot be read", e);
        }
        if (issuer == null) {
            throw new BadJwtException("The token has no issuer");
        }
        final Supplier<JwtDecoder> decoder = decodersByIssuer.get(normalize(issuer));
        if (decoder == null) {
            throw new BadJwtException("Unknown issuer " + issuer);
        }
        try {
            return decoder.get().decode(token);
        } catch (JwtException e) {
            // the answer to the client only says "invalid token": say in the log which token (no secrets) was refused
            log.warn("Token of {} refused ({}): {}", issuer, describeHeader(token), e.getMessage());
            throw e;
        }
    }

    private static String describeHeader(final String token) {
        try {
            final var header = JWTParser.parse(token).getHeader();
            return "alg=" + header.getAlgorithm() + ", kid=" + header.toJSONObject().get("kid");
        } catch (ParseException | RuntimeException e) {
            return "header unreadable";
        }
    }

    /** Creates the decoder on first use (the provider may be unreachable at the start) and keeps it once it works. */
    public static Supplier<JwtDecoder> lazy(final Supplier<JwtDecoder> factory) {
        return new Supplier<>() {
            private JwtDecoder created;

            @Override
            public synchronized JwtDecoder get() {
                if (created == null) {
                    try {
                        created = factory.get();
                    } catch (RuntimeException e) {
                        log.warn("Cannot set up the decoder of an identity provider", e);
                        throw new JwtException("The identity provider is not reachable", e);
                    }
                }
                return created;
            }
        };
    }
}

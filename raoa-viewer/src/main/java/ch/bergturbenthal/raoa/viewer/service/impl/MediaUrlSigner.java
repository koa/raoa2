package ch.bergturbenthal.raoa.viewer.service.impl;

import java.nio.charset.StandardCharsets;
import java.security.GeneralSecurityException;
import java.security.MessageDigest;
import java.security.SecureRandom;
import java.time.Clock;
import java.time.Duration;
import java.time.Instant;
import java.util.Base64;
import java.util.UUID;
import javax.crypto.Mac;
import javax.crypto.spec.SecretKeySpec;
import lombok.extern.slf4j.Slf4j;
import org.springframework.beans.factory.annotation.Autowired;
import org.springframework.beans.factory.annotation.Value;
import org.springframework.stereotype.Service;

import ch.bergturbenthal.raoa.viewer.properties.ViewerProperties;

/**
 * Signs links to media files, so a browser element like a video tag, which cannot send an authorization header, can
 * load a file directly and use range requests.
 * <p>
 * The link carries its own proof (expiry and a signature over album, entry, kind, size and expiry), so any viewer
 * instance can check it without shared state. All instances have to use the same secret: it is taken from
 * <code>raoa.viewer.media-url-secret</code>, otherwise derived from the configured google client secret, which all
 * instances share anyway. Without either, a random secret per instance is used and links only work on the instance that
 * signed them.
 */
@Slf4j
@Service
public class MediaUrlSigner {
    /** longest validity a client may ask for */
    public static final Duration MAX_VALIDITY = Duration.ofHours(24);
    private static final String DERIVATION_LABEL = "raoa media url signing key";
    private final byte[] key;
    private final Duration validity;
    private final Clock clock;

    @Autowired
    public MediaUrlSigner(final ViewerProperties properties,
            @Value("${spring.security.oauth2.client.registration.google.client-secret:}") final String googleClientSecret) {
        this(properties.getMediaUrlSecret(), googleClientSecret, properties.getMediaUrlValidity(), Clock.systemUTC());
    }

    public MediaUrlSigner(final String configuredSecret, final String googleClientSecret, final Duration validity,
            final Clock clock) {
        this.validity = validity;
        this.clock = clock;
        if (configuredSecret != null && !configuredSecret.isBlank()) {
            key = hmac(configuredSecret.getBytes(StandardCharsets.UTF_8),
                    DERIVATION_LABEL.getBytes(StandardCharsets.UTF_8));
        } else if (googleClientSecret != null && !googleClientSecret.isBlank()) {
            key = hmac(googleClientSecret.getBytes(StandardCharsets.UTF_8),
                    DERIVATION_LABEL.getBytes(StandardCharsets.UTF_8));
        } else {
            log.warn("No raoa.viewer.media-url-secret configured: media links are only valid on this instance");
            final byte[] random = new byte[32];
            new SecureRandom().nextBytes(random);
            key = random;
        }
    }

    /** @return expiry and signature, to be appended to the url as <code>exp</code> and <code>sig</code> */
    public Signature sign(final UUID albumId, final String entryId, final String kind, final int maxLength) {
        return sign(albumId, entryId, kind, maxLength, validity);
    }

    /**
     * Like {@link #sign(UUID, String, String, int)} with an own validity (for example a device that shows the photos
     * the whole evening), limited to {@link #MAX_VALIDITY}.
     */
    public Signature sign(final UUID albumId, final String entryId, final String kind, final int maxLength,
            final Duration requestedValidity) {
        final Duration effective = requestedValidity == null || requestedValidity.isNegative()
                || requestedValidity.isZero() ? validity
                        : requestedValidity.compareTo(MAX_VALIDITY) > 0 ? MAX_VALIDITY : requestedValidity;
        final long expiry = clock.instant().plus(effective).getEpochSecond();
        return new Signature(expiry, signature(albumId, entryId, kind, maxLength, expiry));
    }

    public boolean verify(final UUID albumId, final String entryId, final String kind, final int maxLength,
            final long expiry, final String signature) {
        if (signature == null || Instant.ofEpochSecond(expiry).isBefore(clock.instant()))
            return false;
        final byte[] expected = signature(albumId, entryId, kind, maxLength, expiry).getBytes(StandardCharsets.UTF_8);
        return MessageDigest.isEqual(expected, signature.getBytes(StandardCharsets.UTF_8));
    }

    private String signature(final UUID albumId, final String entryId, final String kind, final int maxLength,
            final long expiry) {
        final String data = albumId + "|" + entryId + "|" + kind + "|" + maxLength + "|" + expiry;
        return Base64.getUrlEncoder().withoutPadding().encodeToString(hmac(key, data.getBytes(StandardCharsets.UTF_8)));
    }

    private static byte[] hmac(final byte[] key, final byte[] data) {
        try {
            final Mac mac = Mac.getInstance("HmacSHA256");
            mac.init(new SecretKeySpec(key, "HmacSHA256"));
            return mac.doFinal(data);
        } catch (GeneralSecurityException e) {
            throw new IllegalStateException("HmacSHA256 is not available", e);
        }
    }

    public record Signature(long expiry, String signature) {
    }
}

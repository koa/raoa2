package ch.bergturbenthal.raoa.viewer.service.impl;

import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.time.Clock;
import java.time.Duration;
import java.time.Instant;
import java.time.ZoneOffset;
import java.util.UUID;
import org.junit.jupiter.api.Test;

class MediaUrlSignerTest {
    private static final UUID ALBUM = UUID.fromString("c26d7c78-748b-4a9c-86ac-e80c954d5225");
    private static final String ENTRY = "e48d1b37ab2d467a4b32120df4650dcfd55d4e2b";
    private static final Clock NOW = Clock.fixed(Instant.parse("2026-12-12T10:00:00Z"), ZoneOffset.UTC);

    private static MediaUrlSigner signer(String secret, String googleSecret, Clock clock) {
        return new MediaUrlSigner(secret, googleSecret, Duration.ofHours(6), clock);
    }

    @Test
    void acceptsOwnSignature() {
        final MediaUrlSigner signer = signer("s", null, NOW);
        final MediaUrlSigner.Signature sig = signer.sign(ALBUM, ENTRY, "videothumbnail", 800);
        assertTrue(signer.verify(ALBUM, ENTRY, "videothumbnail", 800, sig.expiry(), sig.signature()));
    }

    @Test
    void anotherInstanceWithTheSameSecretAcceptsIt() {
        final MediaUrlSigner.Signature sig = signer("shared", null, NOW).sign(ALBUM, ENTRY, "videothumbnail", 800);
        assertTrue(
                signer("shared", null, NOW).verify(ALBUM, ENTRY, "videothumbnail", 800, sig.expiry(), sig.signature()));
    }

    @Test
    void instancesWithoutConfiguredSecretShareTheGoogleClientSecret() {
        final MediaUrlSigner.Signature sig = signer(null, "google", NOW).sign(ALBUM, ENTRY, "videothumbnail", 800);
        assertTrue(
                signer("", "google", NOW).verify(ALBUM, ENTRY, "videothumbnail", 800, sig.expiry(), sig.signature()));
    }

    @Test
    void anotherSecretIsRejected() {
        final MediaUrlSigner.Signature sig = signer("one", null, NOW).sign(ALBUM, ENTRY, "videothumbnail", 800);
        assertFalse(
                signer("two", null, NOW).verify(ALBUM, ENTRY, "videothumbnail", 800, sig.expiry(), sig.signature()));
    }

    @Test
    void signatureIsBoundToAlbumEntryKindAndSize() {
        final MediaUrlSigner signer = signer("s", null, NOW);
        final MediaUrlSigner.Signature sig = signer.sign(ALBUM, ENTRY, "videothumbnail", 800);
        assertFalse(signer.verify(UUID.randomUUID(), ENTRY, "videothumbnail", 800, sig.expiry(), sig.signature()));
        assertFalse(signer.verify(ALBUM, "0000000000000000000000000000000000000000", "videothumbnail", 800,
                sig.expiry(), sig.signature()));
        assertFalse(signer.verify(ALBUM, ENTRY, "thumbnail", 800, sig.expiry(), sig.signature()));
        assertFalse(signer.verify(ALBUM, ENTRY, "videothumbnail", 1600, sig.expiry(), sig.signature()));
    }

    @Test
    void expiryCannotBeExtended() {
        final MediaUrlSigner signer = signer("s", null, NOW);
        final MediaUrlSigner.Signature sig = signer.sign(ALBUM, ENTRY, "videothumbnail", 800);
        assertFalse(signer.verify(ALBUM, ENTRY, "videothumbnail", 800, sig.expiry() + 3600, sig.signature()));
    }

    @Test
    void expiredSignatureIsRejected() {
        final MediaUrlSigner.Signature sig = signer("s", null, NOW).sign(ALBUM, ENTRY, "videothumbnail", 800);
        final Clock later = Clock.offset(NOW, Duration.ofHours(7));
        assertFalse(
                signer("s", null, later).verify(ALBUM, ENTRY, "videothumbnail", 800, sig.expiry(), sig.signature()));
        final Clock almost = Clock.offset(NOW, Duration.ofHours(5));
        assertTrue(
                signer("s", null, almost).verify(ALBUM, ENTRY, "videothumbnail", 800, sig.expiry(), sig.signature()));
    }

    @Test
    void missingOrGarbageSignatureIsRejected() {
        final MediaUrlSigner signer = signer("s", null, NOW);
        final long expiry = NOW.instant().plusSeconds(60).getEpochSecond();
        assertFalse(signer.verify(ALBUM, ENTRY, "videothumbnail", 800, expiry, null));
        assertFalse(signer.verify(ALBUM, ENTRY, "videothumbnail", 800, expiry, ""));
        assertFalse(signer.verify(ALBUM, ENTRY, "videothumbnail", 800, expiry, "abc"));
    }

    @Test
    void anOwnValidityIsUsedAndLimited() {
        final MediaUrlSigner signer = signer("s", null, NOW);
        final long now = NOW.instant().getEpochSecond();
        assertTrue(signer.sign(ALBUM, ENTRY, "thumbnail", 800).expiry() == now + 6 * 3600);
        assertTrue(signer.sign(ALBUM, ENTRY, "thumbnail", 800, Duration.ofHours(12)).expiry() == now + 12 * 3600);
        assertTrue(signer.sign(ALBUM, ENTRY, "thumbnail", 800, Duration.ofDays(30)).expiry() == now + 24 * 3600);
        assertTrue(signer.sign(ALBUM, ENTRY, "thumbnail", 800, Duration.ZERO).expiry() == now + 6 * 3600);
        final MediaUrlSigner.Signature longLived = signer.sign(ALBUM, ENTRY, "thumbnail", 800, Duration.ofHours(12));
        assertTrue(signer.verify(ALBUM, ENTRY, "thumbnail", 800, longLived.expiry(), longLived.signature()));
    }
}

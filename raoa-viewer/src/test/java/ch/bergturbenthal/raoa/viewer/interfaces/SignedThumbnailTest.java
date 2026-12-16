package ch.bergturbenthal.raoa.viewer.interfaces;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.mockito.ArgumentMatchers.any;
import static org.mockito.ArgumentMatchers.anyInt;
import static org.mockito.Mockito.mock;
import static org.mockito.Mockito.when;

import ch.bergturbenthal.raoa.libs.service.ThumbnailFilenameService;
import ch.bergturbenthal.raoa.viewer.properties.ViewerProperties;
import ch.bergturbenthal.raoa.viewer.service.impl.MediaUrlSigner;
import io.micrometer.core.instrument.simple.SimpleMeterRegistry;
import java.io.File;
import java.nio.file.Files;
import java.time.Clock;
import java.time.Duration;
import java.util.UUID;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;
import org.springframework.http.HttpStatus;

/** A device without a login (Chromecast) loads photos through a signed link. */
class SignedThumbnailTest {
    private static final UUID ALBUM = UUID.fromString("c26d7c78-748b-4a9c-86ac-e80c954d5225");
    private static final String ENTRY = "e48d1b37ab2d467a4b32120df4650dcfd55d4e2b";
    @TempDir
    File dir;
    private MediaUrlSigner signer;
    private AlbumListController controller;

    @BeforeEach
    void setUp() throws Exception {
        final File thumbnail = new File(dir, "t.jpg");
        Files.write(thumbnail.toPath(), new byte[] { 1, 2, 3 });
        final ThumbnailFilenameService thumbnails = mock(ThumbnailFilenameService.class);
        when(thumbnails.findThumbnailOf(any(), any(), anyInt())).thenReturn(thumbnail);
        signer = new MediaUrlSigner("secret", null, Duration.ofHours(6), Clock.systemUTC());
        controller = new AlbumListController(null, new ViewerProperties(), thumbnails, null, signer,
                new SimpleMeterRegistry());
    }

    private HttpStatus status(final int maxLength, final Long expiry, final String signature) {
        return HttpStatus.valueOf(
                controller.takeThumbnail(ALBUM, ENTRY, maxLength, expiry, signature).block().getStatusCode().value());
    }

    @Test
    void aValidSignedLinkDeliversThePhotoWithoutLogin() {
        final MediaUrlSigner.Signature sig = signer.sign(ALBUM, ENTRY, AlbumListController.IMAGE_LINK_KIND, 1600,
                Duration.ofHours(12));
        assertEquals(HttpStatus.OK, status(1600, sig.expiry(), sig.signature()));
    }

    @Test
    void aWrongSizeOrAForeignSignatureIsRefused() {
        final MediaUrlSigner.Signature sig = signer.sign(ALBUM, ENTRY, AlbumListController.IMAGE_LINK_KIND, 1600);
        assertEquals(HttpStatus.FORBIDDEN, status(3200, sig.expiry(), sig.signature()));
        assertEquals(HttpStatus.FORBIDDEN, status(1600, sig.expiry(), "x" + sig.signature()));
        assertEquals(HttpStatus.FORBIDDEN, status(1600, null, sig.signature()));
    }

    @Test
    void aLinkOfAVideoDoesNotOpenAPhoto() {
        final MediaUrlSigner.Signature sig = signer.sign(ALBUM, ENTRY, AlbumListController.VIDEO_LINK_KIND, 1600);
        assertEquals(HttpStatus.FORBIDDEN, status(1600, sig.expiry(), sig.signature()));
    }
}

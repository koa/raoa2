package ch.bergturbenthal.raoa.viewer.interfaces;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertTrue;
import static org.mockito.ArgumentMatchers.any;
import static org.mockito.Mockito.mock;
import static org.mockito.Mockito.never;
import static org.mockito.Mockito.verify;
import static org.mockito.Mockito.when;

import ch.bergturbenthal.raoa.elastic.model.UploadedFile;
import ch.bergturbenthal.raoa.elastic.model.User;
import ch.bergturbenthal.raoa.elastic.repository.UploadedFileRepository;
import ch.bergturbenthal.raoa.libs.model.UploadResult;
import ch.bergturbenthal.raoa.libs.service.AlbumList;
import ch.bergturbenthal.raoa.viewer.service.AuthorizationManager;
import java.io.ByteArrayInputStream;
import java.io.File;
import java.nio.file.Path;
import java.time.Instant;
import java.util.UUID;
import java.util.concurrent.atomic.AtomicReference;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;
import org.mockito.ArgumentMatchers;
import org.springframework.http.ResponseEntity;
import org.springframework.security.core.context.SecurityContext;
import reactor.core.publisher.Mono;
import tools.jackson.databind.json.JsonMapper;

/**
 * An upload is kept on the server as soon as it has a time of recording, also without an album: the client sorts it
 * into an album when an autoadd time is corrected during the import, without uploading it again.
 */
class ImportControllerTest {
    private static final Instant CAPTURED = Instant.parse("2025-09-20T08:42:01Z");

    @TempDir
    Path uploads;

    private final AlbumList albumList = mock(AlbumList.class);
    private final AuthorizationManager authorizationManager = mock(AuthorizationManager.class);
    private final UploadedFileRepository repository = mock(UploadedFileRepository.class);
    private final AtomicReference<File> tempFile = new AtomicReference<>();
    private ImportController controller;

    @BeforeEach
    void setUp() {
        when(authorizationManager.currentUser(ArgumentMatchers.<SecurityContext> any()))
                .thenReturn(Mono.just(User.builder().id(UUID.randomUUID()).editor(true).build()));
        when(repository.save(any(UploadedFile.class))).thenAnswer(i -> Mono.just(i.getArgument(0)));
        controller = new ImportController(albumList, id -> {
            final File file = uploads.resolve(id.toString()).toFile();
            tempFile.set(file);
            return file;
        }, authorizationManager, repository);
    }

    private UploadResult upload() throws Exception {
        final ResponseEntity<UploadResult> answer = controller
                .importFile(new ByteArrayInputStream(new byte[] { 1, 2, 3 }), "photo.jpg").block();
        assertEquals(200, answer.getStatusCode().value());
        return answer.getBody();
    }

    @Test
    void aFileWithAnAlbumIsKeptWithItsTime() throws Exception {
        final UUID album = UUID.randomUUID();
        when(albumList.captureTime(any())).thenReturn(Mono.just(CAPTURED));
        when(albumList.albumAt(CAPTURED)).thenReturn(Mono.just(album));
        final UploadResult result = upload();
        assertEquals(album, result.getSuggestedAlbum());
        assertEquals(CAPTURED, result.getCaptureTime());
        assertEquals(3, result.getByteCount());
        assertTrue(tempFile.get().exists());
    }

    @Test
    void aFileWithATimeButNoAlbumIsKept() throws Exception {
        when(albumList.captureTime(any())).thenReturn(Mono.just(CAPTURED));
        when(albumList.albumAt(CAPTURED)).thenReturn(Mono.empty());
        final UploadResult result = upload();
        assertNull(result.getSuggestedAlbum());
        assertEquals(CAPTURED, result.getCaptureTime());
        assertTrue(tempFile.get().exists());
        verify(repository).save(ArgumentMatchers.argThat(f -> f.getSuggestedAlbum() == null
                && CAPTURED.equals(f.getCaptureTime()) && "photo.jpg".equals(f.getFilename())));
    }

    @Test
    void aFileWithoutTimeIsNotKept() throws Exception {
        when(albumList.captureTime(any())).thenReturn(Mono.empty());
        final UploadResult result = upload();
        assertNull(result.getSuggestedAlbum());
        assertNull(result.getCaptureTime());
        assertFalse(tempFile.get().exists());
        verify(repository, never()).save(any());
    }

    /** The client reads the time as ISO text (or as a number of seconds). */
    @Test
    void theAnswerCarriesTheTimeAsText() {
        final String json = JsonMapper.builder().build()
                .writeValueAsString(new UploadResult(UUID.randomUUID(), 3, null, CAPTURED));
        assertTrue(json.contains("\"captureTime\":\"2025-09-20T08:42:01Z\""), json);
    }
}

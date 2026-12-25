package ch.bergturbenthal.raoa.viewer.interfaces;

import ch.bergturbenthal.raoa.elastic.model.UploadedFile;
import ch.bergturbenthal.raoa.elastic.model.User;
import ch.bergturbenthal.raoa.elastic.repository.UploadedFileRepository;
import ch.bergturbenthal.raoa.libs.model.UploadResult;
import ch.bergturbenthal.raoa.libs.service.AlbumList;
import ch.bergturbenthal.raoa.libs.service.UploadFilenameService;
import ch.bergturbenthal.raoa.viewer.service.AuthorizationManager;
import lombok.extern.slf4j.Slf4j;
import org.apache.commons.io.IOUtils;
import org.jetbrains.annotations.NotNull;
import org.springframework.http.HttpStatus;
import org.springframework.http.ResponseEntity;
import org.springframework.security.core.context.SecurityContextHolder;
import org.springframework.stereotype.Controller;
import org.springframework.web.bind.annotation.PathVariable;
import org.springframework.web.bind.annotation.PostMapping;
import org.springframework.web.bind.annotation.RequestMapping;
import org.springframework.web.bind.annotation.ResponseBody;
import reactor.core.publisher.Mono;

import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.time.Duration;
import java.time.Instant;
import java.util.Optional;
import java.util.UUID;
import java.util.concurrent.atomic.AtomicReference;

@Slf4j
@Controller
@RequestMapping("rest/import")
public class ImportController {
    private final AlbumList albumList;
    private final UploadFilenameService uploadFilenameService;
    private final AuthorizationManager authorizationManager;
    private final UploadedFileRepository uploadedFileRepository;

    public ImportController(final AlbumList albumList, final UploadFilenameService uploadFilenameService,
            final AuthorizationManager authorizationManager, final UploadedFileRepository uploadedFileRepository) {
        this.albumList = albumList;
        this.uploadFilenameService = uploadFilenameService;
        this.authorizationManager = authorizationManager;
        this.uploadedFileRepository = uploadedFileRepository;
    }

    @PostMapping("{filename}")
    @ResponseBody
    public Mono<ResponseEntity<UploadResult>> importFile(InputStream inputStream, final @PathVariable String filename)
            throws IOException {
        Instant startImport = Instant.now();
        final Optional<User> optionalUser = authorizationManager.currentUser(SecurityContextHolder.getContext())
                .blockOptional();
        if (optionalUser.isEmpty()) {
            return Mono.just(ResponseEntity.status(HttpStatus.FORBIDDEN).build());
        }
        final User user = optionalUser.get();
        if (!user.isEditor() && !user.isSuperuser()) {
            return Mono.just(ResponseEntity.status(HttpStatus.FORBIDDEN).build());
        }
        final UUID fileId = UUID.randomUUID();
        final File tempFile = uploadFilenameService.createTempUploadFile(fileId);
        try {
            Instant startStore = Instant.now();
            final long byteCount;
            try (final OutputStream fos = new FileOutputStream(tempFile)) {
                byteCount = IOUtils.copyLarge(inputStream, fos);
            }
            Instant startDetect = Instant.now();

            AtomicReference<Instant> startSave = new AtomicReference<>();

            // a file with a time of recording stays on the server also without an album (removed after 24 hours like
            // every upload): the client sorts it into an album when an autoadd time is corrected, without uploading
            // it again
            return albumList.captureTime(tempFile.toPath())
                    .flatMap(captureTime -> albumList.albumAt(captureTime).map(Optional::of)
                            .defaultIfEmpty(Optional.empty()).doOnNext(v -> startSave.set(Instant.now()))
                            .flatMap(detectedAlbum -> uploadedFileRepository.save(UploadedFile.builder().fileId(fileId)
                                    .uploadedUser(user.getId()).filename(filename).uploadTime(Instant.now())
                                    .suggestedAlbum(detectedAlbum.orElse(null)).captureTime(captureTime).build())))
                    .map(file -> new UploadResult(fileId, byteCount, file.getSuggestedAlbum(), file.getCaptureTime()))
                    .switchIfEmpty(Mono.fromSupplier(() -> {
                        // no time of recording: the import does not take this file, the copy is not needed
                        log.info("No time of recording found in {}", filename);
                        tempFile.delete();
                        return new UploadResult(fileId, byteCount, null, null);
                    })).map(body -> {
                        final Instant startSaveInstant = startSave.get() != null ? startSave.get() : Instant.now();
                        final Duration prepareTime = Duration.between(startImport, startStore);
                        final Duration transferTime = Duration.between(startStore, startDetect);
                        final Duration detectTime = Duration.between(startDetect, startSaveInstant);
                        final Duration saveEntryTime = Duration.between(startSaveInstant, Instant.now());
                        return ResponseEntity.ok()
                                .header("Server-Timing",
                                        createTiming(prepareTime, "identify", "Identify User") + ", "
                                                + createTiming(transferTime, "upload", "Upload Data") + ", "
                                                + createTiming(detectTime, "detect", "detect Album") + ", "
                                                + createTiming(saveEntryTime, "save", "Save Result"))
                                .body(body);
                    }).doOnError(ex -> {
                        log.warn("Cannot import file {}", filename, ex);
                        tempFile.delete();
                    });
        } catch (IOException ex) {
            log.warn("Cannot create file " + tempFile, ex);
            tempFile.delete();
            throw ex;
        }
    }

    @NotNull
    private static String createTiming(final Duration prepareTime, final String key, final String description) {
        return key + ";dur=" + prepareTime.toMillis() + ";desc=\"" + description + "\"";
    }
}

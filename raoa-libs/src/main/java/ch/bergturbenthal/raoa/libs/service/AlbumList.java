package ch.bergturbenthal.raoa.libs.service;

import java.nio.file.Path;
import java.time.Instant;
import java.util.List;
import java.util.UUID;
import lombok.Value;
import reactor.core.publisher.Flux;
import reactor.core.publisher.Mono;

public interface AlbumList {

    void resetCache();

    /** true as soon as the list of the albums has been read once; stays true when it is read again later */
    boolean isReady();

    FileImporter createImporter(final Updater.CommitContext context);

    Flux<FoundAlbum> listAlbums();

    Flux<String> listParentDirs();

    Mono<GitAccess> getAlbum(UUID albumId);

    Mono<UUID> createAlbum(List<String> albumPath);

    Mono<UUID> detectTargetAlbum(Path file);

    /**
     * The time of recording of a photo or video, as the import sorts it into an album (camera time without zone in
     * {@code raoa.time-zone}); empty for a file that the import does not take.
     */
    Mono<Instant> captureTime(Path file);

    /** The album whose autoadd time is the latest one before the time; empty if there is none. */
    Mono<UUID> albumAt(Instant time);

    @Value
    class FoundAlbum {
        UUID albumId;
        GitAccess access;
    }
}

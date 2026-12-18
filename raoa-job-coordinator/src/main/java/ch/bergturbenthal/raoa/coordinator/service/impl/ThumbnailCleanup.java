package ch.bergturbenthal.raoa.coordinator.service.impl;

import ch.bergturbenthal.raoa.coordinator.model.CoordinatorProperties;
import ch.bergturbenthal.raoa.elastic.service.impl.ElasticSearchDataViewService;
import ch.bergturbenthal.raoa.libs.properties.Properties;
import ch.bergturbenthal.raoa.libs.service.AlbumList;
import ch.bergturbenthal.raoa.libs.service.GitAccess;
import ch.bergturbenthal.raoa.libs.service.ThumbnailFilenameService;
import ch.bergturbenthal.raoa.libs.service.impl.DefaultThumbnailFilenameService;
import io.micrometer.core.instrument.Counter;
import io.micrometer.core.instrument.MeterRegistry;
import io.micrometer.core.instrument.Timer;
import lombok.Value;
import lombok.extern.slf4j.Slf4j;
import org.springframework.scheduling.annotation.Scheduled;
import org.springframework.stereotype.Service;

import java.io.File;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.time.Duration;
import java.time.Instant;
import java.util.HashSet;
import java.util.Arrays;
import java.util.List;
import java.util.Set;
import java.util.concurrent.atomic.AtomicLong;
import java.util.stream.Collectors;
import java.util.stream.Stream;

/**
 * Removes the previews (thumbnail dir: {@code <album>/<size>/<ab>/<rest>.jpg|.mp4}, named by the object id of the file)
 * of files that are not in the album any more, of albums that do not exist any more and unfinished temp files.
 * <p>
 * Nothing else removes them: the poller deletes the index documents of a vanished file, not its previews. The tree of
 * the album decides (every media file in it keeps its previews, valid or not), so the previews of a replaced photo (new
 * object id), a deleted photo or video and the 100 pixel video previews of earlier versions go. Safeguards against
 * deleting too much: files younger than {@code min-age}, no deletion in an album whose tree reads as empty, a vanished
 * album only when it was missing in two runs in a row (the album list skips a repository that cannot be read for a
 * moment), no deletion at all while the album list is empty, and a dry run (default) that only logs and counts.
 */
@Slf4j
@Service
public class ThumbnailCleanup {
    private static final Duration TICK_WAIT = Duration.ofMinutes(15);

    private final AlbumList albumList;
    private final Properties properties;
    private final CoordinatorProperties.ThumbnailCleanup settings;
    private final Timer timer;
    private final Counter failures;
    private final Counter deletedFiles;
    private final Counter deletedBytes;
    private final AtomicLong orphanFiles = new AtomicLong();
    private final AtomicLong orphanBytes = new AtomicLong();
    private final AtomicLong lastRun = new AtomicLong();
    private Instant lastRunStart = Instant.EPOCH;
    private Set<String> missingAlbumsLastRun = Set.of();

    public ThumbnailCleanup(final AlbumList albumList, final Properties properties,
            final CoordinatorProperties coordinatorProperties, final MeterRegistry meterRegistry) {
        this.albumList = albumList;
        this.properties = properties;
        this.settings = coordinatorProperties.getThumbnailCleanup();
        timer = Timer.builder("raoa.thumbnail-cleanup").description("Duration of a run of the preview cleanup")
                .register(meterRegistry);
        failures = Counter.builder("raoa.thumbnail-cleanup.failures").description("Failed runs of the preview cleanup")
                .register(meterRegistry);
        deletedFiles = Counter.builder("raoa.thumbnail-cleanup.deleted.files")
                .description("Deleted preview files (not counted in a dry run)").register(meterRegistry);
        deletedBytes = Counter.builder("raoa.thumbnail-cleanup.deleted.bytes")
                .description("Bytes of deleted preview files (not counted in a dry run)").register(meterRegistry);
        meterRegistry.gauge("raoa.thumbnail-cleanup.orphan.files", orphanFiles);
        meterRegistry.gauge("raoa.thumbnail-cleanup.orphan.bytes", orphanBytes);
        meterRegistry.gauge("raoa.thumbnail-cleanup.last-run", lastRun);
    }

    @Value
    public static class Result {
        long files;
        long bytes;

        static Result add(final Result a, final Result b) {
            return new Result(a.files + b.files, a.bytes + b.bytes);
        }
    }

    @Scheduled(fixedDelay = 15 * 60 * 1000, initialDelay = 10 * 60 * 1000)
    public void tick() {
        if (!settings.isEnabled() || properties.getThumbnailDir() == null)
            return;
        final Instant now = Instant.now();
        if (Duration.between(lastRunStart, now).compareTo(settings.getInterval()) < 0)
            return;
        lastRunStart = now;
        try {
            timer.record(this::run);
        } catch (Exception ex) {
            failures.increment();
            log.warn("Preview cleanup failed", ex);
        }
    }

    private void run() {
        final File root = properties.getThumbnailDir();
        if (!root.isDirectory())
            return;
        final List<AlbumList.FoundAlbum> albums = albumList.listAlbums().collectList().block(Duration.ofMinutes(10));
        if (albums == null || albums.isEmpty()) {
            log.warn("Preview cleanup: the album list is empty, nothing is deleted");
            return;
        }
        final boolean dryRun = settings.isDryRun();
        final Instant olderThan = Instant.now().minus(settings.getMinAge());
        Result orphans = new Result(0, 0);
        final Set<String> albumDirs = new HashSet<>();
        for (AlbumList.FoundAlbum album : albums) {
            albumDirs.add(album.getAlbumId().toString());
            final File albumDir = new File(root, album.getAlbumId().toString());
            if (!albumDir.isDirectory())
                continue;
            try {
                final Set<String> valid = validIds(album.getAccess());
                if (valid.isEmpty()) {
                    log.warn("Preview cleanup: no media files in {}, left alone", album.getAlbumId());
                    continue;
                }
                orphans = Result.add(orphans, cleanAlbumDirectory(albumDir, valid, olderThan, dryRun));
            } catch (Exception ex) {
                failures.increment();
                log.warn("Preview cleanup of album {} failed", album.getAlbumId(), ex);
            }
        }
        final Set<String> missing = new HashSet<>();
        final String[] dirs = root.list();
        if (dirs != null)
            for (String dir : dirs)
                if (!albumDirs.contains(dir) && new File(root, dir).isDirectory())
                    missing.add(dir);
        for (String dir : missing)
            if (missingAlbumsLastRun.contains(dir))
                orphans = Result.add(orphans, cleanAlbumDirectory(new File(root, dir), Set.of(), olderThan, dryRun));
        missingAlbumsLastRun = missing;
        orphanFiles.set(orphans.getFiles());
        orphanBytes.set(orphans.getBytes());
        lastRun.set(Instant.now().getEpochSecond());
        log.info("Preview cleanup {}: {} files, {} MB of previews without file or album", dryRun ? "(dry run)" : "",
                orphans.getFiles(), orphans.getBytes() / 1_000_000);
        if (!dryRun) {
            deletedFiles.increment(orphans.getFiles());
            deletedBytes.increment(orphans.getBytes());
        }
    }

    private static Set<String> validIds(final GitAccess access) {
        final Set<String> ids = access.listFiles(ElasticSearchDataViewService.MEDIA_FILE_FILTER)
                .map(entry -> entry.getFileId().name()).collect(Collectors.toSet()).block(Duration.ofMinutes(10));
        return ids == null ? Set.of() : ids;
    }

    /**
     * Deletes (or, in a dry run, only counts) the files of one album directory that are not the preview of one of the
     * {@code validIds} (object ids as hex text) and are older than {@code olderThan}. A file is a preview when it is
     * {@code <size>/<first two characters of the id>/<rest of the id>.jpg} or {@code .mp4}. Empty directories are
     * removed.
     */
    static Result cleanAlbumDirectory(final File albumDir, final Set<String> validIds, final Instant olderThan,
            final boolean dryRun) {
        long files = 0;
        long bytes = 0;
        final Path base = albumDir.toPath();
        final List<Path> all;
        try (Stream<Path> walk = Files.walk(base)) {
            all = walk.sorted((a, b) -> b.compareTo(a)).collect(Collectors.toList());
        } catch (IOException ex) {
            throw new IllegalStateException("Cannot list " + albumDir, ex);
        }
        for (Path path : all) {
            final File file = path.toFile();
            if (file.isDirectory()) {
                if (!dryRun && !path.equals(base)) {
                    final String[] content = file.list();
                    if (content != null && content.length == 0)
                        file.delete();
                }
                continue;
            }
            if (Instant.ofEpochMilli(file.lastModified()).isAfter(olderThan) || isPreviewOf(base, path, validIds))
                continue;
            files++;
            bytes += file.length();
            if (!dryRun && !file.delete())
                log.warn("Cannot delete {}", file);
        }
        if (!dryRun && albumDir.isDirectory()) {
            final String[] content = albumDir.list();
            if (content != null && content.length == 0)
                albumDir.delete();
        }
        return new Result(files, bytes);
    }

    private static boolean isPreviewOf(final Path base, final Path file, final Set<String> validIds) {
        final Path relative = base.relativize(file);
        if (relative.getNameCount() != 3)
            return false;
        final String size = relative.getName(0).toString();
        final int scale = Arrays.stream(DefaultThumbnailFilenameService.SCALES)
                .filter(s -> Integer.toString(s).equals(size)).findFirst().orElse(0);
        if (scale == 0)
            return false;
        final String prefix = relative.getName(1).toString();
        final String name = relative.getName(2).toString();
        final int dot = name.indexOf('.');
        if (dot < 0)
            return false;
        final String extension = name.substring(dot);
        // videos have previews from 800 pixels up only (FileAndScale.hasVideo); a smaller .mp4 is a leftover of earlier
        // versions
        final boolean knownExtension = extension.equals(".jpg")
                || extension.equals(".mp4") && scale >= ThumbnailFilenameService.FileAndScale.MIN_VIDEO_SIZE;
        return knownExtension && validIds.contains(prefix + name.substring(0, dot));
    }
}

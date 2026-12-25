package ch.bergturbenthal.raoa.libs.service.impl;

import ch.bergturbenthal.raoa.libs.model.AlbumMeta;
import ch.bergturbenthal.raoa.libs.properties.Properties;
import ch.bergturbenthal.raoa.libs.service.AlbumList;
import ch.bergturbenthal.raoa.libs.service.AsyncService;
import ch.bergturbenthal.raoa.libs.service.FileImporter;
import ch.bergturbenthal.raoa.libs.service.GitAccess;
import ch.bergturbenthal.raoa.libs.service.Updater;
import ch.bergturbenthal.raoa.libs.util.RefreshingCache;
import ch.bergturbenthal.raoa.libs.util.TikaUtil;
import io.micrometer.core.instrument.Counter;
import io.micrometer.core.instrument.Gauge;
import io.micrometer.core.instrument.MeterRegistry;
import io.micrometer.core.instrument.Timer;
import lombok.Value;
import lombok.extern.slf4j.Slf4j;
import org.apache.tika.exception.TikaException;
import org.apache.tika.io.TikaInputStream;
import org.apache.tika.metadata.Metadata;
import org.apache.tika.parser.AutoDetectParser;
import org.apache.tika.sax.BodyContentHandler;
import org.eclipse.jgit.api.Git;
import org.eclipse.jgit.lib.ObjectId;
import org.jetbrains.annotations.NotNull;
import org.springframework.stereotype.Service;
import org.xml.sax.SAXException;
import reactor.core.publisher.Flux;
import reactor.core.publisher.Mono;
import reactor.core.scheduler.Scheduler;
import reactor.core.scheduler.Schedulers;
import reactor.util.function.Tuple2;
import reactor.util.function.Tuples;

import java.io.File;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.time.Duration;
import java.time.Instant;
import java.time.format.DateTimeFormatter;
import java.util.Arrays;
import java.util.Collection;
import java.util.Collections;
import java.util.HashMap;
import java.util.HashSet;
import java.util.List;
import java.util.Map;
import java.util.Optional;
import java.util.Set;
import java.util.SortedMap;
import java.util.TreeMap;
import java.util.UUID;
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.concurrent.atomic.AtomicInteger;
import java.util.concurrent.atomic.AtomicLong;
import java.util.function.Consumer;
import java.util.function.Function;
import java.util.stream.Collectors;
import java.util.stream.Stream;

@Slf4j
@Service
public class BareAlbumList implements AlbumList {
    public static final Duration MAX_REPOSITORY_CACHE_TIME = Duration.ofMinutes(5);
    public static final Duration MAX_AUTOINDEX_CACHE_TIME = Duration.ofMinutes(5);
    /** A file without album reads the autoadd index again if it is older than this. */
    public static final Duration AUTOADD_REFRESH_ON_MISS = Duration.ofSeconds(15);
    /** How long such a file waits for the new index. */
    public static final Duration AUTOADD_REFRESH_WAIT = Duration.ofSeconds(30);
    /** How often the directories are compared with the last scan. */
    public static final Duration DIRECTORY_CHECK_INTERVAL = Duration.ofSeconds(5);
    /** How long a request waits for the list that is read after a change of the directories. */
    public static final Duration DIRECTORY_CHANGE_WAIT = Duration.ofSeconds(5);
    private static final Collection<String> IMPORTING_TYPES = new HashSet<>(
            Arrays.asList("image/jpeg", "image/tiff", "application/mp4", "video/mp4"));
    /**
     * All albums, read from the repository directory (every album: its metadata from the disk). With hundreds of albums
     * on a hard disk that takes tens of seconds, so an old list is answered while a new one is read (see
     * RefreshingCache).
     */
    private final RefreshingCache<Map<UUID, GitAccess>> repositories;
    private final RefreshingCache<SortedMap<Instant, UUID>> autoaddIndex;
    private final Timer scanTimer;
    private final Counter scanFailures;
    private final AtomicInteger scannedAlbums;
    /** The albums of the last scan by directory: only new directories have to be opened (see scanRepositories). */
    private volatile Map<Path, KnownRepository> knownRepositories = Map.of();
    /** Set if the next scan may reuse {@link #knownRepositories}: the periodic scan reads everything again. */
    /** see {@link #AUTOADD_REFRESH_ON_MISS}, changeable for tests */
    volatile Duration autoaddRefreshOnMiss = AUTOADD_REFRESH_ON_MISS;
    private final AtomicBoolean incrementalScan = new AtomicBoolean();
    private final AtomicLong nextDirectoryCheck = new AtomicLong(System.nanoTime());
    /*
     * private final ExecutorService ioExecutor = Executors.newFixedThreadPool( 50, new ThreadFactory() { AtomicInteger
     * threadId = new AtomicInteger();
     * @Override public Thread newThread(final Runnable r) { return new Thread(r, "git-thread-" +
     * threadId.incrementAndGet()); } });
     */
    private final AsyncService asyncService;
    private final MeterRegistry meterRegistry;
    private final Scheduler processScheduler;
    private final Path repoRootPath;
    private final Properties properties;

    public BareAlbumList(Properties properties, MeterRegistry meterRegistry, final AsyncService asyncService) {
        this.properties = properties;
        this.asyncService = asyncService;

        processScheduler = Schedulers.newBoundedElastic(2, 300, "process");
        repoRootPath = this.properties.getRepository().toPath();
        if (!Files.isDirectory(repoRootPath)) {
            try {
                Files.createDirectories(repoRootPath);
            } catch (IOException e) {
                throw new RuntimeException(e);
            }
        }
        this.meterRegistry = meterRegistry;
        scanTimer = Timer.builder("raoa.album-scan")
                .description("Time to read all albums from the repository directory").register(meterRegistry);
        scanFailures = Counter.builder("raoa.album-scan.failures").description("Failed scans of the albums")
                .register(meterRegistry);
        scannedAlbums = meterRegistry.gauge("raoa.album-scan.albums", new AtomicInteger());
        repositories = new RefreshingCache<>("the list of the albums", this::scanRepositories,
                MAX_REPOSITORY_CACHE_TIME);
        autoaddIndex = new RefreshingCache<>("the autoadd index", this::scanAutoaddIndex, MAX_AUTOINDEX_CACHE_TIME);
        Gauge.builder("raoa.album-scan.age", repositories, cache -> {
            final Duration age = cache.age();
            return age == null ? -1 : age.toMillis() / 1000.0;
        }).description("Age of the list of the albums, -1 if there is none yet").baseUnit("seconds")
                .register(meterRegistry);
        // read the albums now, so the first request does not have to wait for it
        repositories.refresh();
    }

    @Override
    public boolean isReady() {
        // not hasValue(): that is false while the list is read again after resetCache(), and the pod would leave the
        // load
        // balancing at every new album
        if (!repositories.hasLoadedOnce()) {
            // no request would start another try if the first one failed, but the readiness probe asks again and again
            repositories.refresh();
        }
        return repositories.hasLoadedOnce();
    }

    private static void listSubdirs(final Path dir, final Consumer<Path> fluxSink) throws IOException {
        final List<Path> subdirs;
        try (final Stream<Path> pathStream = Files.list(dir)) {
            subdirs = pathStream.filter(e -> Files.isReadable(e) && Files.isExecutable(e) && Files.isDirectory(e))
                    .toList();
        }
        for (Path d : subdirs) {
            if (d.getFileName().toString().endsWith(".git")) {
                fluxSink.accept(d);
            } else {
                final Path dotGitDir = d.resolve(".git");
                if (Files.isDirectory(dotGitDir)) {
                    fluxSink.accept(dotGitDir);
                } else {
                    listSubdirs(d, fluxSink);
                }
            }
        }
    }

    /** Forgets the list of the albums: the next request waits until the disk is read again. */
    @Override
    public void resetCache() {
        repositories.invalidate();
        autoaddIndex.invalidate();
    }

    /**
     * The list of the albums. A change of the directories (e.g. a new album that the viewer created) is noticed within
     * {@link #DIRECTORY_CHECK_INTERVAL}, without reading all the repositories again: only the new ones are opened.
     */
    private Mono<Map<UUID, GitAccess>> currentRepositories() {
        return Mono.defer(() -> {
            final long now = System.nanoTime();
            final long next = nextDirectoryCheck.get();
            if (now - next < 0 || !repositories.hasLoadedOnce()
                    || !nextDirectoryCheck.compareAndSet(next, now + DIRECTORY_CHECK_INTERVAL.toNanos())) {
                return repositories.get();
            }
            return asyncService.asyncMono(this::directoriesChanged).onErrorReturn(false).flatMap(changed -> {
                if (!changed) {
                    return repositories.get();
                }
                log.info("The directories of the albums have changed, read the new ones");
                incrementalScan.set(true);
                // a slow scan that runs already must not block the caller: it gets the old list then
                return repositories.getFresh().timeout(DIRECTORY_CHANGE_WAIT).onErrorResume(e -> repositories.get());
            });
        });
    }

    private boolean directoriesChanged() throws IOException {
        final Set<Path> dirs = new HashSet<>();
        listSubdirs(repoRootPath, dirs::add);
        return !dirs.equals(knownRepositories.keySet());
    }

    private Mono<Map<UUID, GitAccess>> scanRepositories() {
        return Mono.defer(() -> {
            final long start = System.nanoTime();
            final Map<Path, KnownRepository> before = incrementalScan.getAndSet(false) ? knownRepositories : Map.of();
            return listSubdirs(repoRootPath).flatMap(p -> {
                final KnownRepository known = before.get(p);
                if (known != null)
                    return Mono.just(Tuples.of(p, known));
                final GitAccess access = BareGitAccess.accessOf(p, repoRootPath.relativize(p), asyncService,
                        processScheduler, meterRegistry);
                return access.getMetadata().map(m -> Tuples.of(p, new KnownRepository(access, m.getAlbumId())))
                        .onErrorResume(ex -> {
                            // one broken repository must not hide all the others (and is not read again at every
                            // check of the directories, only by the periodic scan)
                            log.warn("Cannot read the metadata of " + p, ex);
                            return Mono.just(Tuples.of(p, new KnownRepository(access, null)));
                        });
            }, 4).collectList().map(list -> {
                final Map<Path, KnownRepository> scanned = new HashMap<>();
                list.forEach(t -> scanned.put(t.getT1(), t.getT2()));
                knownRepositories = Map.copyOf(scanned);
                final Map<UUID, GitAccess> reps = new HashMap<>();
                scanned.values().stream().filter(k -> k.getAlbumId() != null)
                        .forEach(k -> reps.put(k.getAlbumId(), k.getAccess()));
                return reps;
            }).doOnNext(reps -> {
                final Duration duration = Duration.ofNanos(System.nanoTime() - start);
                scanTimer.record(duration);
                scannedAlbums.set(reps.size());
                log.info("Read {} albums in {} ms", reps.size(), duration.toMillis());
            }).doOnError(e -> scanFailures.increment());
        });
    }

    private Mono<SortedMap<Instant, UUID>> scanAutoaddIndex() {
        return repositories.get().flatMap(reps -> Flux.fromIterable(reps.entrySet())
                .flatMap(e -> e.getValue().readAutoadd().map(t -> new AutoaddEntry(t, e.getKey())).onErrorResume(ex -> {
                    // one broken album must not disable the autoadd of all others
                    log.warn("Cannot read autoadd of album " + e.getKey(), ex);
                    return Flux.empty();
                }), 10)
                .collect(Collectors.toMap(AutoaddEntry::getTime, AutoaddEntry::getId, (a, b) -> b, TreeMap::new)));
    }

    private Flux<Path> listSubdirs(Path dir) {
        return asyncService.asyncFlux(sink -> {
            final Path metaDir = dir.resolve(".meta.git");
            if (!Files.exists(metaDir)) {
                log.info("Waiting for " + metaDir);
                while (!Files.exists(metaDir))
                    Thread.sleep(1000);
            }
            listSubdirs(dir, sink);
        });
    }

    @Override
    public FileImporter createImporter(final Updater.CommitContext context) {
        return new FileImporter() {
            private final Map<UUID, Mono<Updater>> pendingUpdaters = Collections.synchronizedMap(new HashMap<>());

            @Override
            public Mono<Void> close() {
                return Flux.fromIterable(pendingUpdaters.keySet())
                        .map(k -> Optional.ofNullable(pendingUpdaters.remove(k))).filter(Optional::isPresent)
                        .flatMap(Optional::get, 3).flatMap(Updater::close).then();
            }

            public @NotNull Mono<Tuple2<UUID, ObjectId>> importFile(final Path file) {
                final String originalFileName = file.getFileName().toString();
                return importFile(file, originalFileName);
            }

            public @NotNull Mono<Tuple2<UUID, ObjectId>> importFile(final Path file, final String originalFileName) {
                return importFile(file, originalFileName, id -> Mono.just(true));
            }

            public @NotNull Mono<Tuple2<UUID, ObjectId>> importFile(final Path file, final String originalFileName,
                    Function<UUID, Mono<Boolean>> albumFilter) {
                return doImportFile(file, originalFileName, albumFilter, createTimestamp -> albumOf(createTimestamp));
            }

            @Override
            public Mono<Tuple2<UUID, ObjectId>> importFileIntoRepository(final Path file, final String originalFileName,
                    final UUID selectedRepository) {
                return doImportFile(file, originalFileName, album -> Mono.just(true),
                        date -> Mono.just(selectedRepository));
            }

            @NotNull
            private Mono<Tuple2<UUID, ObjectId>> doImportFile(final Path file, final String originalFileName,
                    final Function<UUID, Mono<Boolean>> albumFilter,
                    final Function<Instant, Mono<UUID>> repositorySelector) {
                return currentRepositories().flatMap(
                        reps -> asyncService.asyncMonoOptional(() -> detectTimestamp(file)).flatMap(createTimestamp -> {
                            final String prefix = DateTimeFormatter.ofPattern("yyyy-MM-dd-HH-mm-ss")
                                    .format(createTimestamp.atZone(properties.getTimeZone().toZoneId()));
                            final String targetFilename = prefix + "-" + originalFileName;
                            return repositorySelector.apply(createTimestamp).filterWhen(albumFilter)
                                    .flatMap(repositoryId -> findRepository(reps, repositoryId)
                                            .flatMap(access -> pendingUpdaters.computeIfAbsent(repositoryId,
                                                    k -> access.createUpdater().cache()))
                                            .flatMap(updater -> updater.importFile(file, targetFilename, true)
                                                    .map(objectId -> Tuples.of(repositoryId, objectId))
                                                    .onErrorResume(e -> {
                                                        log.warn("Cannot import file " + file, e);
                                                        return Mono.empty();
                                                    })));
                        }));
            }

            @Override
            public @NotNull Mono<Boolean> commitAll() {
                return Flux.fromIterable(pendingUpdaters.values()).flatMap(m -> m)
                        .flatMap((Updater updater) -> updater.commit(context)).reduce((b1, b2) -> b1 && b2)
                        .defaultIfEmpty(Boolean.TRUE).doFinally(signal -> pendingUpdaters.clear())
                        // the list of the albums does not change by a commit: keep the old one while it is read again
                        .doFinally(signal -> repositories.refresh());
            }
        };
    }

    @Override
    public Mono<UUID> detectTargetAlbum(final Path file) {
        return captureTime(file).flatMap(this::albumOf);
    }

    @Override
    public Mono<Instant> captureTime(final Path file) {
        return currentRepositories().flatMap(reps -> asyncService.asyncMonoOptional(() -> detectTimestamp(file)));
    }

    @Override
    public Mono<UUID> albumAt(final Instant time) {
        return albumOf(time);
    }

    private Optional<Instant> detectTimestamp(final Path file) throws IOException, SAXException, TikaException {
        AutoDetectParser parser = new AutoDetectParser();
        BodyContentHandler handler = new BodyContentHandler();
        Metadata metadata = new Metadata();
        try (final TikaInputStream inputStream = TikaInputStream.get(file)) {
            parser.parse(inputStream, handler, metadata);
        } catch (Throwable e) {
            log.error("Error while parsing file {}", file, e);
            return Optional.empty();
        }
        final String mediaType = metadata.get(Metadata.CONTENT_TYPE);
        if (!IMPORTING_TYPES.contains(mediaType)) {
            log.info("Unsupported content type: " + mediaType);
            return Optional.empty();
        }
        return TikaUtil.extractCreateTime(metadata, properties.getTimeZone());
    }

    @Override
    public Flux<FoundAlbum> listAlbums() {
        return currentRepositories().flatMapIterable(Map::entrySet).map(e -> new FoundAlbum(e.getKey(), e.getValue()));
    }

    @Override
    public Flux<String> listParentDirs() {
        return currentRepositories().flatMapIterable(Map::values).flatMap(GitAccess::getFullPath, 2).map(f -> {
            final int i = f.lastIndexOf('/');
            if (i < 0)
                return f;
            return f.substring(0, i);
        }).distinct();
    }

    @Override
    public Mono<GitAccess> getAlbum(final UUID albumId) {
        return currentRepositories().flatMap(reps -> Mono.justOrEmpty(reps.get(albumId)))
                // an album that is not in an old list may be a new one: look into the list that is read now
                .switchIfEmpty(Mono.defer(() -> repositories.isStale()
                        ? repositories.getFresh().flatMap(reps -> Mono.justOrEmpty(reps.get(albumId)))
                        : Mono.empty()));
    }

    /**
     * Looks up a repository in the (cached) list of the repositories. Another process (e.g. the viewer) may have
     * created the album since the list was read, so an unknown album causes one rescan before it is given up.
     */
    private Mono<GitAccess> findRepository(final Map<UUID, GitAccess> knownRepositories, final UUID repositoryId) {
        final GitAccess known = knownRepositories.get(repositoryId);
        if (known != null) {
            return Mono.just(known);
        }
        return Mono.defer(() -> {
            resetCache();
            return repositories.get().flatMap(reps -> Mono.justOrEmpty(reps.get(repositoryId)));
        }).switchIfEmpty(Mono.fromRunnable(() -> log.warn("Album {} not found", repositoryId)));
    }

    @Override
    public Mono<UUID> createAlbum(final List<String> albumPath) {
        return asyncService.asyncMono(() -> {
            File dir = properties.getRepository();
            for (String name : albumPath) {
                dir = new File(dir, name);
            }
            dir = new File(dir.getParent(), dir.getName() + ".git");
            if (!dir.exists()) {
                Git.init().setDirectory(dir).setBare(true).call();
            }
            return dir;
        }).map(File::toPath)
                .flatMap(p -> BareGitAccess
                        .accessOf(p, repoRootPath.relativize(p), asyncService, processScheduler, meterRegistry)
                        .getMetadata().map(AlbumMeta::getAlbumId).doOnNext(signal -> resetCache()));
    }

    /**
     * The album whose autoadd time is the latest one before the timestamp. The index is read by every pod on its own
     * (see docs/ereignisse-zwischen-pods.md), so an autoadd that was set on another pod is not in it yet. A file
     * without album therefore reads the index once again, if the one at hand is not just fresh.
     */
    Mono<UUID> albumOf(final Instant timestamp) {
        return autoaddIndex.get().flatMap(index -> Mono.justOrEmpty(albumIn(index, timestamp)))
                .switchIfEmpty(Mono.defer(() -> {
                    final Duration age = autoaddIndex.age();
                    if (age == null || age.compareTo(autoaddRefreshOnMiss) < 0) {
                        return Mono.empty();
                    }
                    log.info("No album for {} in an autoadd index of {} s, read it again", timestamp, age.toSeconds());
                    // every album keeps its master branch cached for some seconds: look at the disk again
                    knownRepositories.values().forEach(k -> k.getAccess().forgetCachedState());
                    return autoaddIndex.getFresh().timeout(AUTOADD_REFRESH_WAIT)
                            .flatMap(index -> Mono.justOrEmpty(albumIn(index, timestamp)))
                            .onErrorResume(e -> Mono.empty());
                }));
    }

    private static Optional<UUID> albumIn(final SortedMap<Instant, UUID> index, final Instant timestamp) {
        final SortedMap<Instant, UUID> before = index.headMap(timestamp);
        return before.isEmpty() ? Optional.empty() : Optional.of(before.get(before.lastKey()));
    }

    @Value
    private static class KnownRepository {
        GitAccess access;
        UUID albumId;
    }

    @Value
    private static class AutoaddEntry {
        Instant time;
        UUID id;
    }
}

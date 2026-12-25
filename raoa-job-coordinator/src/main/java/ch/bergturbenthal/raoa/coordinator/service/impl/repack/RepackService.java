package ch.bergturbenthal.raoa.coordinator.service.impl.repack;

import ch.bergturbenthal.raoa.coordinator.model.CoordinatorProperties;
import ch.bergturbenthal.raoa.libs.properties.Properties;
import ch.bergturbenthal.raoa.libs.service.AlbumList;
import ch.bergturbenthal.raoa.libs.service.GitAccess;
import io.micrometer.core.instrument.Counter;
import io.micrometer.core.instrument.MeterRegistry;
import io.micrometer.core.instrument.Timer;
import jakarta.annotation.PreDestroy;
import java.io.File;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.time.Duration;
import java.time.Instant;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.UUID;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.Executors;
import java.util.concurrent.ScheduledExecutorService;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicLong;
import java.util.concurrent.locks.ReentrantLock;
import java.util.function.Function;
import java.util.stream.Stream;
import lombok.extern.slf4j.Slf4j;
import org.springframework.beans.factory.annotation.Autowired;
import org.springframework.stereotype.Service;

/**
 * Runs {@link RepositoryRepacker} over every repository below {@code raoa.repository}, one after the other, with
 * {@code raoa.coordinator.repack.interval} from the end of a run to the start of the next (on threads of its own: a
 * full repack of a big album takes hours and must not hold a scheduler thread of the coordinator). Instead of the
 * repack cron job of the chart (helm {@code repack.inCoordinator}).
 * <p>
 * An import packs its new objects at once ({@link #importStarted}, {@link #importFinished}), on a thread of its own so
 * that it does not wait behind the hourly run, and the paired instances are told about the album only afterwards
 * ({@link #holdsBack}): they then fetch one pack instead of thousands of loose objects.
 */
@Slf4j
@Service
public class RepackService {
    /** a transfer of the album is running: tried again after this, for at most {@link #TRANSFER_WAIT} */
    static final Duration TRANSFER_RETRY = Duration.ofSeconds(30);
    static final Duration TRANSFER_WAIT = Duration.ofMinutes(10);

    private final CoordinatorProperties.Repack settings;
    private final File root;
    private final ScheduledExecutorService runner;
    private final ScheduledExecutorService importRunner;
    private final ScheduledExecutorService touch;
    private final RepositoryRepacker repacker;
    private final Timer timer;
    private final MeterRegistry meterRegistry;
    private final AtomicLong lastRun = new AtomicLong();
    private final Function<UUID, Path> albumPath;
    /** albums with an import going on or its repack still to do, with their number of imports */
    private final Map<UUID, Integer> held = new ConcurrentHashMap<>();
    /** one repack per repository at a time: the hourly run and the one after an import */
    private final Map<Path, ReentrantLock> locks = new ConcurrentHashMap<>();

    @Autowired
    public RepackService(final CoordinatorProperties coordinatorProperties, final Properties properties,
            final MeterRegistry meterRegistry, final AlbumList albumList) {
        this(coordinatorProperties.getRepack(), properties.getRepository(), meterRegistry,
                album -> albumList.getAlbum(album).flatMap(GitAccess::getRepository)
                        .map(repository -> repository.getDirectory().toPath()).block(Duration.ofMinutes(1)),
                true);
    }

    RepackService(final CoordinatorProperties.Repack settings, final File root, final MeterRegistry meterRegistry,
            final Function<UUID, Path> albumPath, final boolean schedule) {
        this.settings = settings;
        this.root = root;
        this.meterRegistry = meterRegistry;
        this.albumPath = albumPath;
        timer = Timer.builder("raoa.repack.run").description("Duration of a run over all repositories")
                .register(meterRegistry);
        meterRegistry.gauge("raoa.repack.last-run", lastRun);
        if (!settings.isEnabled() || root == null) {
            runner = null;
            importRunner = null;
            touch = null;
            repacker = null;
            return;
        }
        runner = Executors.newSingleThreadScheduledExecutor(r -> new Thread(r, "repack"));
        importRunner = Executors.newSingleThreadScheduledExecutor(r -> new Thread(r, "repack-import"));
        touch = Executors.newSingleThreadScheduledExecutor(r -> new Thread(r, "repack-lock"));
        repacker = new RepositoryRepacker(RepositoryRepacker.Settings.builder().maxPacks(settings.getMaxPacks())
                .pruneExpire(settings.getPruneExpire()).pruneInterval(settings.getPruneInterval())
                .settleTime(settings.getSettleTime()).build(), touch);
        if (schedule) {
            runner.scheduleWithFixedDelay(() -> timer.record(this::run), 5 * 60, settings.getInterval().toSeconds(),
                    TimeUnit.SECONDS);
            log.info("Repack of the repositories below {} every {}", root, settings.getInterval());
        }
    }

    /** An import into the album begins: its news waits for the repack after it. Nothing when the repack is off. */
    public void importStarted(final UUID album) {
        if (repacker != null && album != null)
            held.merge(album, 1, Integer::sum);
    }

    /** The import ended (also when it failed: what it wrote is loose all the same): pack it now, then release. */
    public void importFinished(final UUID album) {
        if (repacker == null || album == null)
            return;
        final Instant start = Instant.now();
        importRunner.execute(() -> packAfterImport(album, start));
    }

    /** Whether the paired instances must not be told about this album yet. */
    public boolean holdsBack(final UUID album) {
        return album != null && held.containsKey(album);
    }

    private void release(final UUID album) {
        held.computeIfPresent(album, (id, count) -> count > 1 ? count - 1 : null);
    }

    private void packAfterImport(final UUID album, final Instant start) {
        boolean again = false;
        try {
            final Path repository = albumPath.apply(album);
            if (repository == null) {
                log.warn("Album {} not found for the repack after its import", album);
                return;
            }
            final String name = root.toPath().relativize(repository).toString();
            final ReentrantLock lock = lock(repository);
            if (!lock.tryLock()) {
                // the hourly run works on this album (a full repack may take hours): the other albums do not wait
                again = true;
                importRunner.schedule(() -> packAfterImport(album, start), TRANSFER_RETRY.toMillis(),
                        TimeUnit.MILLISECONDS);
                return;
            }
            final RepositoryRepacker.Result result;
            try {
                result = repacker.packNew(repository, Instant.now());
            } finally {
                lock.unlock();
            }
            switch (result.getOutcome()) {
                case NOTHING_TO_DO -> {
                }
                case LEFT_FOR_TRANSFER -> {
                    if (Instant.now().isBefore(start.plus(TRANSFER_WAIT))) {
                        again = true;
                        importRunner.schedule(() -> packAfterImport(album, start), TRANSFER_RETRY.toMillis(),
                                TimeUnit.MILLISECONDS);
                    } else {
                        log.info("{}: transfer running for {}, the new objects stay for the hourly run", name,
                                TRANSFER_WAIT);
                        count("left-for-transfer");
                    }
                }
                case DONE -> {
                    log.info("{}: packed the new objects of an import, {} objects checked", name,
                            result.getCheckedObjects());
                    count("packed-new");
                }
            }
        } catch (PackVerifier.CorruptPackException ex) {
            log.error("Album {}: the pack of the import failed the check, the objects stay loose: {}", album,
                    ex.getMessage());
            count("corrupt");
        } catch (IOException | RuntimeException ex) {
            log.warn("Album {}: cannot pack the new objects of the import", album, ex);
            count("failed");
        } finally {
            if (!again)
                release(album);
        }
    }

    @FunctionalInterface
    private interface Repack {
        RepositoryRepacker.Result run() throws IOException;
    }

    private ReentrantLock lock(final Path repository) {
        return locks.computeIfAbsent(repository.toAbsolutePath().normalize(), path -> new ReentrantLock());
    }

    private RepositoryRepacker.Result locked(final Path repository, final Repack repack) throws IOException {
        final ReentrantLock lock = lock(repository);
        lock.lock();
        try {
            return repack.run();
        } finally {
            lock.unlock();
        }
    }

    private void count(final String result) {
        Counter.builder("raoa.repack.repositories").description("Repositories handled by the repack, by result")
                .tag("result", result).register(meterRegistry).increment();
    }

    void run() {
        final List<Path> repositories;
        try {
            repositories = findRepositories(root.toPath());
        } catch (IOException | RuntimeException ex) {
            log.warn("Cannot list the repositories below {}", root, ex);
            count("failed");
            return;
        }
        for (final Path repository : repositories) {
            if (Thread.currentThread().isInterrupted()) {
                log.info("Repack stopped");
                return;
            }
            final String name = root.toPath().relativize(repository).toString();
            try {
                final RepositoryRepacker.Result result = locked(repository,
                        () -> repacker.repack(repository, Instant.now()));
                switch (result.getOutcome()) {
                    case NOTHING_TO_DO -> {
                    }
                    case LEFT_FOR_TRANSFER -> {
                        log.info("{}: transfer running, left for the next run", name);
                        count("left-for-transfer");
                    }
                    case DONE -> {
                        if (result.isFull()) {
                            log.info("{}: full repack (packs before {}, loose {}), {} objects checked", name,
                                    result.getPacksBefore(), result.getLooseBefore(), result.getCheckedObjects());
                            count("full");
                        }
                        if (result.isPackedNew()) {
                            log.info("{}: packed new objects, {} objects checked", name, result.getCheckedObjects());
                            count("packed-new");
                        }
                        if (result.isPruned()) {
                            log.info("{}: pruned unreachable objects older than {} (loose before: {})", name,
                                    settings.getPruneExpire(), result.getLooseBefore());
                            count("pruned");
                        }
                    }
                }
            } catch (PackVerifier.CorruptPackException ex) {
                log.error("{}: the new pack failed the check, the old packs stay, not tried again until the packs "
                        + "change: {}", name, ex.getMessage());
                count("corrupt");
            } catch (IOException | RuntimeException ex) {
                log.warn("{}: repack failed (a failed full repack is not tried again until the packs change; git fsck "
                        + "--full shows why)", name, ex);
                count("failed");
            }
        }
        lastRun.set(Instant.now().getEpochSecond());
    }

    /**
     * The repositories as the script found them: directories ending in {@code .git} (not looked into), the others
     * searched further; hidden directories only for {@code .meta.git} at the top. A new album that is still being
     * fetched ({@code .git-partial}) is not taken.
     */
    static List<Path> findRepositories(final Path root) throws IOException {
        final List<Path> result = new ArrayList<>();
        final Path meta = root.resolve(".meta.git");
        if (Files.isDirectory(meta))
            result.add(meta);
        collect(root, result);
        return result;
    }

    private static void collect(final Path dir, final List<Path> result) throws IOException {
        final List<Path> children;
        try (Stream<Path> list = Files.list(dir)) {
            children = list.filter(Files::isDirectory).filter(p -> !p.getFileName().toString().startsWith(".")).sorted()
                    .toList();
        }
        for (final Path child : children) {
            if (child.getFileName().toString().endsWith(".git"))
                result.add(child);
            else
                collect(child, result);
        }
    }

    @PreDestroy
    public void stop() {
        if (runner != null)
            runner.shutdownNow();
        if (importRunner != null)
            importRunner.shutdownNow();
        if (touch != null)
            touch.shutdownNow();
    }
}

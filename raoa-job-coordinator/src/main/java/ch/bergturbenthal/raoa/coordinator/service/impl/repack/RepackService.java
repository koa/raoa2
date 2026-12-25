package ch.bergturbenthal.raoa.coordinator.service.impl.repack;

import ch.bergturbenthal.raoa.coordinator.model.CoordinatorProperties;
import ch.bergturbenthal.raoa.libs.properties.Properties;
import io.micrometer.core.instrument.Counter;
import io.micrometer.core.instrument.MeterRegistry;
import io.micrometer.core.instrument.Timer;
import jakarta.annotation.PreDestroy;
import java.io.File;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.time.Instant;
import java.util.ArrayList;
import java.util.List;
import java.util.concurrent.Executors;
import java.util.concurrent.ScheduledExecutorService;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicLong;
import java.util.stream.Stream;
import lombok.extern.slf4j.Slf4j;
import org.springframework.stereotype.Service;

/**
 * Runs {@link RepositoryRepacker} over every repository below {@code raoa.repository}, one after the other, with
 * {@code raoa.coordinator.repack.interval} from the end of a run to the start of the next (on threads of its own: a
 * full repack of a big album takes hours and must not hold a scheduler thread of the coordinator). Instead of the
 * repack cron job of the chart (helm {@code repack.inCoordinator}).
 */
@Slf4j
@Service
public class RepackService {
    private final CoordinatorProperties.Repack settings;
    private final File root;
    private final ScheduledExecutorService runner;
    private final ScheduledExecutorService touch;
    private final RepositoryRepacker repacker;
    private final Timer timer;
    private final MeterRegistry meterRegistry;
    private final AtomicLong lastRun = new AtomicLong();

    public RepackService(final CoordinatorProperties coordinatorProperties, final Properties properties,
            final MeterRegistry meterRegistry) {
        settings = coordinatorProperties.getRepack();
        root = properties.getRepository();
        this.meterRegistry = meterRegistry;
        timer = Timer.builder("raoa.repack.run").description("Duration of a run over all repositories")
                .register(meterRegistry);
        meterRegistry.gauge("raoa.repack.last-run", lastRun);
        if (!settings.isEnabled() || root == null) {
            runner = null;
            touch = null;
            repacker = null;
            return;
        }
        runner = Executors.newSingleThreadScheduledExecutor(r -> new Thread(r, "repack"));
        touch = Executors.newSingleThreadScheduledExecutor(r -> new Thread(r, "repack-lock"));
        repacker = new RepositoryRepacker(RepositoryRepacker.Settings.builder().maxPacks(settings.getMaxPacks())
                .pruneExpire(settings.getPruneExpire()).pruneInterval(settings.getPruneInterval())
                .settleTime(settings.getSettleTime()).build(), touch);
        runner.scheduleWithFixedDelay(() -> timer.record(this::run), 5 * 60, settings.getInterval().toSeconds(),
                TimeUnit.SECONDS);
        log.info("Repack of the repositories below {} every {}", root, settings.getInterval());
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
                final RepositoryRepacker.Result result = repacker.repack(repository, Instant.now());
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
        if (touch != null)
            touch.shutdownNow();
    }
}

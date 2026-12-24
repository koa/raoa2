package ch.bergturbenthal.raoa.libs.service.impl;

import lombok.extern.slf4j.Slf4j;

import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.attribute.FileTime;
import java.time.Duration;
import java.time.Instant;
import java.util.HashMap;
import java.util.Iterator;
import java.util.Map;
import java.util.UUID;
import java.util.concurrent.Executors;
import java.util.concurrent.ScheduledExecutorService;
import java.util.function.Supplier;

/**
 * Keeps a transfer of a repository (clone, fetch or push over HTTP) and the repack job of the helm chart apart.
 * <p>
 * {@code git repack -d} deletes the old packs as soon as the new one is written. A transfer that reads them at that
 * moment breaks off. Both sides announce themselves with a file in the directory of the repository (the volume is
 * shared by the pods and the job). A file that is not touched for {@link #STALE} is dead (a pod or the job is gone):
 * <ul>
 * <li>{@code raoa-repack.lock}: the repack job works on the repository. The job touches it every minute.
 * <li>{@code raoa-transfer.<id>.lease}: this process serves a transfer of the repository. {@link #refresh()} touches
 * the file every few seconds, {@link #GRACE} after the last request it is removed.
 * </ul>
 * A transfer writes its lease first and looks for the lock afterwards, the job writes the lock first and looks for
 * leases afterwards: at least one of them sees the other. The transfer that sees the lock gives way
 * ({@link RepackRunningException}, HTTP 503 with Retry-After), the job that sees a lease skips the repository and comes
 * back at the next run.
 */
@Slf4j
public class TransferLease implements AutoCloseable {
    public static final String REPACK_LOCK = "raoa-repack.lock";
    public static final String LEASE_PREFIX = "raoa-transfer.";
    public static final String LEASE_SUFFIX = ".lease";
    /** A file that was not touched for this long belongs to something that does not run any more. */
    public static final Duration STALE = Duration.ofMinutes(3);
    /** How long the lease stays after the last request: a fetch is more than one request. */
    public static final Duration GRACE = Duration.ofSeconds(30);
    private static final Duration REFRESH_INTERVAL = Duration.ofSeconds(15);

    /** The repack job works on the repository: no transfer now. */
    public static class RepackRunningException extends Exception {
        public RepackRunningException(final Path repository) {
            super("The repository " + repository + " is being repacked");
        }
    }

    /** A transfer that is running; closing it ends it. */
    public interface Handle extends AutoCloseable {
        @Override
        void close();
    }

    private static final class Entry {
        int running;
        Instant idleSince;
    }

    private final String owner = UUID.randomUUID().toString();
    private final Supplier<Instant> clock;
    private final Map<Path, Entry> active = new HashMap<>();
    private final ScheduledExecutorService scheduler;

    public TransferLease() {
        this(Instant::now, true);
    }

    TransferLease(final Supplier<Instant> clock, final boolean scheduled) {
        this.clock = clock;
        if (scheduled) {
            scheduler = Executors.newSingleThreadScheduledExecutor(runnable -> {
                final Thread thread = new Thread(runnable, "transfer-lease");
                thread.setDaemon(true);
                return thread;
            });
            scheduler.scheduleWithFixedDelay(this::refresh, REFRESH_INTERVAL.toSeconds(), REFRESH_INTERVAL.toSeconds(),
                    java.util.concurrent.TimeUnit.SECONDS);
        } else
            scheduler = null;
    }

    private Path leaseFile(final Path repository) {
        return repository.resolve(LEASE_PREFIX + owner + LEASE_SUFFIX);
    }

    /** The repack job works on the repository (its lock was touched within {@link #STALE}). */
    public static boolean repackRunning(final Path repository, final Instant now) {
        try {
            final Path lock = repository.resolve(REPACK_LOCK);
            return Files.exists(lock) && Files.getLastModifiedTime(lock).toInstant().isAfter(now.minus(STALE));
        } catch (IOException e) {
            log.warn("Cannot read the repack lock of {}", repository, e);
            return false;
        }
    }

    private void touch(final Path file, final Instant now) throws IOException {
        if (!Files.exists(file))
            Files.createFile(file);
        Files.setLastModifiedTime(file, FileTime.from(now));
    }

    /**
     * Announces a transfer of the repository.
     *
     * @param repository
     *            the directory of the (bare) repository
     *
     * @return ends the transfer when closed
     *
     * @throws RepackRunningException
     *             the repack job works on the repository at the moment
     */
    public synchronized Handle acquire(final Path repository) throws RepackRunningException {
        final Instant now = clock.get();
        final Entry entry = active.computeIfAbsent(repository, key -> new Entry());
        entry.running++;
        entry.idleSince = null;
        try {
            touch(leaseFile(repository), now);
        } catch (IOException e) {
            // better to serve the transfer without the protection than not at all (a read only volume)
            log.warn("Cannot write the lease in {}", repository, e);
        }
        if (repackRunning(repository, now)) {
            release(repository);
            throw new RepackRunningException(repository);
        }
        final boolean[] closed = { false };
        return () -> {
            synchronized (TransferLease.this) {
                if (!closed[0]) {
                    closed[0] = true;
                    release(repository);
                }
            }
        };
    }

    private void release(final Path repository) {
        final Entry entry = active.get(repository);
        if (entry == null)
            return;
        entry.running--;
        if (entry.running <= 0) {
            entry.running = 0;
            entry.idleSince = clock.get();
        }
    }

    /**
     * Ends the lease of a repository at once and removes its file. For a directory that is about to be moved: the lease
     * file would go along and stay in the repository under its new name.
     */
    public synchronized void forget(final Path repository) {
        active.remove(repository);
        try {
            Files.deleteIfExists(leaseFile(repository));
        } catch (IOException e) {
            log.warn("Cannot remove the lease in {}", repository, e);
        }
    }

    /** Touches the lease of every running transfer and removes the ones that ended a while ago. */
    public synchronized void refresh() {
        final Instant now = clock.get();
        for (final Iterator<Map.Entry<Path, Entry>> it = active.entrySet().iterator(); it.hasNext();) {
            final Map.Entry<Path, Entry> item = it.next();
            final Entry entry = item.getValue();
            final Path file = leaseFile(item.getKey());
            if (!Files.isDirectory(item.getKey())) {
                // moved or deleted meanwhile (a new album is fetched into <path>.git-partial and moved when complete):
                // touching would only fail, and a lease file made now would not be where a repack looks for it
                log.debug("The repository {} is gone, forgetting its lease", item.getKey());
                it.remove();
                continue;
            }
            try {
                if (entry.running > 0 || entry.idleSince.isAfter(now.minus(GRACE)))
                    touch(file, now);
                else {
                    Files.deleteIfExists(file);
                    it.remove();
                }
            } catch (IOException e) {
                log.warn("Cannot update the lease {}", file, e);
                if (entry.running <= 0)
                    it.remove();
            }
        }
    }

    @Override
    public synchronized void close() {
        if (scheduler != null)
            scheduler.shutdownNow();
        for (final Path repository : active.keySet()) {
            try {
                Files.deleteIfExists(leaseFile(repository));
            } catch (IOException e) {
                log.warn("Cannot remove the lease in {}", repository, e);
            }
        }
        active.clear();
    }
}

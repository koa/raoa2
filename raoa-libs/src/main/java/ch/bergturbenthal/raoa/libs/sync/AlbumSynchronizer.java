package ch.bergturbenthal.raoa.libs.sync;

import ch.bergturbenthal.raoa.libs.service.impl.TransferLease;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardCopyOption;
import java.time.Duration;
import java.time.Instant;
import java.util.ArrayList;
import java.util.Collection;
import java.util.Comparator;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.Optional;
import java.util.UUID;
import java.util.concurrent.ExecutionException;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.Future;
import lombok.extern.slf4j.Slf4j;
import org.eclipse.jgit.api.Git;
import org.eclipse.jgit.lib.Constants;
import org.eclipse.jgit.lib.ObjectId;
import org.eclipse.jgit.lib.Ref;
import org.eclipse.jgit.lib.RefUpdate;
import org.eclipse.jgit.lib.Repository;
import org.eclipse.jgit.revwalk.RevWalk;
import org.eclipse.jgit.storage.file.FileRepositoryBuilder;

/**
 * Brings the albums of another instance to this one: the albums that this instance has are advanced to the commit of
 * the other one when that is further on, the albums it lacks are taken as far as the selection allows. This side only
 * fetches; the other instance does the same with this one's albums.
 * <p>
 * Nothing is removed, and nothing is merged except the data of external sources ({@link ResultFileMerge}). When both
 * instances have commits that the other one lacks (a {@link Outcome#CONFLICT}), the album is left alone and reported
 * until somebody has merged it by hand (clone, pull the other side, merge, push back): the album then contains the
 * commit of the other instance and is {@link Outcome#AHEAD}. The commit of the other instance is fetched into a ref of
 * its own ({@code trackingRef}) first, so that the objects are kept and the decision needs no further transfer.
 */
@Slf4j
public class AlbumSynchronizer {
    /**
     * The path of the metadata repository: it is synchronized first, before the albums, and is never "not selected".
     */
    public static final String META_PATH = ".meta";
    private static final String MASTER = Constants.R_HEADS + Constants.MASTER;

    /** What happened to an album. */
    public enum Outcome {
        /** same commit on both sides */
        IN_SYNC,
        /** fetched: new, or brought up to date */
        UPDATED,
        /** this instance is further on, the other one has to fetch */
        AHEAD,
        /** not taken because of the selection */
        NOT_SELECTED,
        /** both sides have commits that the other lacks */
        CONFLICT,
        /** could not be fetched, tried again at the next run */
        FAILED,
        /**
         * needs a transfer, but the album is being repacked now, there (the other instance said so) or here (the lock
         * of the repack job): tried again at the next run
         */
        REPACKING
    }

    /** The transfer of one album from the other instance. */
    public interface Transport {
        /**
         * Fetches {@code refs/heads/master} of the album of the other instance into the ref {@code trackingRef} of the
         * repository (forced: that ref is only for this purpose).
         */
        void fetch(Repository target, UUID albumId, String trackingRef) throws IOException;
    }

    /** Which of the albums that do not exist here yet are taken. */
    public record Selection(Integer newAlbumLimit, Instant newAlbumsSince) {
        public static final Selection ALL = new Selection(null, null);
    }

    public record AlbumResult(UUID albumId, String path, Outcome outcome, String localHead, String remoteHead,
            String message) {
    }

    public record Report(List<AlbumResult> albums) {
        public List<AlbumResult> of(final Outcome outcome) {
            return albums.stream().filter(a -> a.outcome() == outcome).toList();
        }

        public int count(final Outcome outcome) {
            return (int) albums.stream().filter(a -> a.outcome() == outcome).count();
        }
    }

    /** A conflict that is known from an earlier run: while both heads stay the same nothing is fetched again. */
    public record KnownConflict(UUID albumId, String localHead, String remoteHead) {
    }

    private final Path root;
    private final Transport transport;
    private final String trackingRef;
    private final TransferLease lease;
    private final int attempts;
    private final Duration retryPause;

    /**
     * @param root
     *            the directory of the repositories (the new ones are made below it)
     * @param trackingRef
     *            the ref for the commit of the other instance, one per pairing
     * @param attempts
     *            how often a fetch is tried before the album counts as failed
     * @param retryPause
     *            the pause before the second attempt, it grows fourfold for each further one
     */
    public AlbumSynchronizer(final Path root, final Transport transport, final String trackingRef,
            final TransferLease lease, final int attempts, final Duration retryPause) {
        this.root = root.toAbsolutePath().normalize();
        this.transport = transport;
        this.trackingRef = trackingRef;
        this.lease = lease;
        this.attempts = Math.max(1, attempts);
        this.retryPause = retryPause;
    }

    /**
     * @param remote
     *            the albums of the other instance
     * @param local
     *            the repository directories of the albums that exist here, by album id
     * @param known
     *            the conflicts of the last run
     * @param parallel
     *            how many albums are fetched at the same time
     */
    public Report sync(final Collection<AlbumHead> remote, final Map<UUID, Path> local, final Selection selection,
            final Collection<KnownConflict> known, final int parallel) {
        return sync(remote, local, selection, known, parallel, Progress.NONE);
    }

    /** Told while a run goes on, from the threads of the run. */
    public interface Progress {
        Progress NONE = new Progress() {
            @Override
            public void planned(final int albums) {
            }

            @Override
            public void done(final AlbumResult result) {
            }
        };

        /** the number of albums that the run looks at (held ones and the selected new ones) */
        void planned(int albums);

        /** one of them is finished */
        void done(AlbumResult result);
    }

    /** As {@link #sync(Collection, Map, Selection, Collection, int)}, telling the progress. */
    public Report sync(final Collection<AlbumHead> remote, final Map<UUID, Path> local, final Selection selection,
            final Collection<KnownConflict> known, final int parallel, final Progress progress) {
        final List<AlbumHead> offered = remote.stream().filter(r -> r.head() != null).toList();
        final List<AlbumResult> results = new ArrayList<>();
        final List<AlbumHead> existing = new ArrayList<>();
        final List<AlbumHead> missing = new ArrayList<>();
        for (final AlbumHead album : offered)
            (local.containsKey(album.id()) ? existing : missing).add(album);
        final List<AlbumHead> selected = select(offered, local.keySet(), selection);

        // the metadata first: it tells who may see which album, and the other albums are of no use without it
        final List<AlbumHead> work = new ArrayList<>();
        work.addAll(existing);
        work.addAll(selected);
        work.sort(Comparator.comparing((AlbumHead a) -> !META_PATH.equals(a.path())).thenComparing(AlbumHead::headTime,
                Comparator.reverseOrder()));
        final Map<UUID, KnownConflict> knownById = new HashMap<>();
        known.forEach(k -> knownById.put(k.albumId(), k));
        progress.planned(work.size());

        final ExecutorService executor = Executors.newFixedThreadPool(Math.max(1, parallel), runnable -> {
            final Thread thread = new Thread(runnable, "album-sync");
            thread.setDaemon(true);
            return thread;
        });
        try {
            final List<AlbumHead> first = work.stream().filter(a -> META_PATH.equals(a.path())).toList();
            final List<AlbumHead> others = work.stream().filter(a -> !META_PATH.equals(a.path())).toList();
            for (final AlbumHead album : first)
                results.add(told(progress, syncOne(album, local.get(album.id()), knownById.get(album.id()))));
            final List<Future<AlbumResult>> futures = new ArrayList<>();
            for (final AlbumHead album : others)
                futures.add(executor.submit(
                        () -> told(progress, syncOne(album, local.get(album.id()), knownById.get(album.id())))));
            for (int i = 0; i < futures.size(); i++) {
                try {
                    results.add(futures.get(i).get());
                } catch (InterruptedException e) {
                    Thread.currentThread().interrupt();
                    throw new IllegalStateException("interrupted", e);
                } catch (ExecutionException e) {
                    final AlbumHead album = others.get(i);
                    results.add(told(progress, failed(album, e.getCause())));
                }
            }
        } finally {
            executor.shutdownNow();
        }
        for (final AlbumHead album : missing)
            if (!selected.contains(album))
                results.add(new AlbumResult(album.id(), album.path(), Outcome.NOT_SELECTED, null, album.head(), null));
        return new Report(results);
    }

    private static AlbumResult told(final Progress progress, final AlbumResult result) {
        try {
            progress.done(result);
        } catch (RuntimeException e) {
            log.warn("Cannot tell the progress", e);
        }
        return result;
    }

    /**
     * The missing albums that are taken: the metadata repository always, the others when they belong to the newest ones
     * of everything the other instance offers (by {@link AlbumHead#age()}: the timestamp the album is sorted by, not
     * the time of its last commit; not older than the date, at most as many as the limit). The ranking covers all
     * offered albums, so an old album that was removed here is not fetched again, and an old album that somebody
     * changed lately (a cover, tags, fetched results) is still old.
     */
    static List<AlbumHead> select(final List<AlbumHead> offered, final java.util.Set<UUID> held,
            final Selection selection) {
        final List<AlbumHead> selected = new ArrayList<>(
                offered.stream().filter(a -> META_PATH.equals(a.path()) && !held.contains(a.id())).toList());
        offered.stream().filter(a -> !META_PATH.equals(a.path()))
                .filter(a -> selection.newAlbumsSince() == null || !a.age().isBefore(selection.newAlbumsSince()))
                .sorted(Comparator.comparing(AlbumHead::age).reversed())
                .limit(selection.newAlbumLimit() == null ? Long.MAX_VALUE : Math.max(0, selection.newAlbumLimit()))
                .filter(a -> !held.contains(a.id())).forEach(selected::add);
        return selected;
    }

    private static AlbumResult failed(final AlbumHead album, final Throwable cause) {
        log.warn("Cannot synchronize album {} ({})", album.path(), album.id(), cause);
        final String message = cause.getMessage() == null ? cause.getClass().getSimpleName() : cause.getMessage();
        return new AlbumResult(album.id(), album.path(), Outcome.FAILED, null, album.head(), message);
    }

    /** The album is being repacked there or here: nothing was transferred. */
    private static final class RepackingException extends IOException {
        RepackingException(final String message) {
            super(message);
        }

        static RepackingException there(final AlbumHead album) {
            return new RepackingException(
                    "The other instance is repacking " + album.path() + "; tried again at the next run");
        }

        static RepackingException here(final AlbumHead album) {
            return new RepackingException(
                    "The repack job works on " + album.path() + " here; tried again at the next run");
        }
    }

    private AlbumResult syncOne(final AlbumHead album, final Path directory, final KnownConflict known) {
        try {
            return directory == null ? takeNew(album) : update(album, directory, known);
        } catch (RepackingException e) {
            log.info("{}", e.getMessage());
            return new AlbumResult(album.id(), album.path(), Outcome.REPACKING, null, album.head(), e.getMessage());
        } catch (RuntimeException | IOException e) {
            return failed(album, e);
        }
    }

    private AlbumResult update(final AlbumHead album, final Path directory, final KnownConflict known)
            throws IOException {
        try (Repository repository = open(directory)) {
            final ObjectId local = repository.resolve(MASTER);
            final String localHead = local == null ? null : local.name();
            if (album.head().equals(localHead))
                return result(album, Outcome.IN_SYNC, localHead);
            if (known != null && album.head().equals(known.remoteHead()) && localHead != null
                    && localHead.equals(known.localHead()))
                return result(album, Outcome.CONFLICT, localHead);
            if (!repository.getObjectDatabase().has(ObjectId.fromString(album.head()))) {
                if (album.beingRepacked())
                    throw RepackingException.there(album);
                fetch(repository, directory, album);
            }
            return classify(album, repository, local);
        }
    }

    /** The commit of the other instance is in the repository now: where does it stand against ours? */
    private AlbumResult classify(final AlbumHead album, final Repository repository, final ObjectId local)
            throws IOException {
        final ObjectId remote = ObjectId.fromString(album.head());
        final String localHead = local == null ? null : local.name();
        try (RevWalk walk = new RevWalk(repository)) {
            if (local != null) {
                if (walk.isMergedInto(walk.parseCommit(remote), walk.parseCommit(local)))
                    return result(album, Outcome.AHEAD, localHead);
                if (!walk.isMergedInto(walk.parseCommit(local), walk.parseCommit(remote))) {
                    final Optional<ObjectId> merged = ResultFileMerge.merge(repository, local, remote);
                    if (merged.isEmpty()) {
                        log.info("Album {} ({}) has diverged: here {}, there {}", album.path(), album.id(), localHead,
                                album.head());
                        return result(album, Outcome.CONFLICT, localHead);
                    }
                    log.info("Album {} ({}) has diverged and was merged: here {}, there {}, merged {}", album.path(),
                            album.id(), localHead, album.head(), merged.get().name());
                    moveMaster(repository, local, merged.get(), "sync: merge with " + album.head());
                    return result(album, Outcome.UPDATED, localHead);
                }
            }
        }
        moveMaster(repository, local, remote, "sync: fast-forward to " + album.head());
        return result(album, Outcome.UPDATED, localHead);
    }

    private static void moveMaster(final Repository repository, final ObjectId old, final ObjectId target,
            final String message) throws IOException {
        final RefUpdate update = repository.updateRef(MASTER);
        update.setNewObjectId(target);
        update.setExpectedOldObjectId(old == null ? ObjectId.zeroId() : old);
        update.setRefLogMessage(message, false);
        final RefUpdate.Result result = update.update();
        if (result != RefUpdate.Result.NEW && result != RefUpdate.Result.FAST_FORWARD)
            throw new IOException("The album changed during the update (" + result + ")");
    }

    /** A new album: fetched into a directory next to the final one, which is moved into place when it is complete. */
    private AlbumResult takeNew(final AlbumHead album) throws IOException {
        if (album.beingRepacked())
            throw RepackingException.there(album);
        final Path target = targetOf(album.path());
        final Path partial = target.resolveSibling(target.getFileName() + "-partial");
        if (Files.exists(target)) {
            // an empty repository that waits for its content (the .meta.git of a new installation) is filled
            try (Repository existing = open(target)) {
                if (existing.resolve(MASTER) != null)
                    throw new IOException("The path " + album.path() + " belongs to another album (master "
                            + existing.resolve(MASTER).name() + ")");
                fetch(existing, target, album);
                return classify(album, existing, null);
            }
        }
        deleteTree(partial);
        Files.createDirectories(partial.getParent());
        try (Git git = Git.init().setDirectory(partial.toFile()).setBare(true).call()) {
            disableAutoGc(git.getRepository());
            fetch(git.getRepository(), partial, album);
            final RefUpdate update = git.getRepository().updateRef(MASTER);
            update.setNewObjectId(ObjectId.fromString(album.head()));
            update.setRefLogMessage("sync: new album", false);
            final RefUpdate.Result result = update.update();
            if (result != RefUpdate.Result.NEW)
                throw new IOException("Cannot set master of the new album (" + result + ")");
            git.getRepository().updateRef(Constants.HEAD).link(MASTER);
        } catch (org.eclipse.jgit.api.errors.GitAPIException e) {
            throw new IOException(e);
        } catch (IOException | RuntimeException e) {
            lease.forget(partial);
            deleteTree(partial);
            throw e;
        }
        // the lease file would be moved along and stay in the album
        lease.forget(partial);
        Files.move(partial, target, StandardCopyOption.ATOMIC_MOVE);
        return result(album, Outcome.UPDATED, null);
    }

    private void fetch(final Repository repository, final Path directory, final AlbumHead album) throws IOException {
        IOException last = null;
        Duration pause = retryPause;
        for (int attempt = 1; attempt <= attempts; attempt++) {
            try (TransferLease.Handle ignored = lease.acquire(directory)) {
                transport.fetch(repository, album.id(), trackingRef);
                return;
            } catch (TransferLease.RepackRunningException e) {
                // takes minutes to hours: no use trying again within this run
                throw RepackingException.here(album);
            } catch (IOException | RuntimeException e) {
                last = e instanceof IOException io ? io : new IOException(e);
            }
            log.info("Fetch of {} failed (attempt {} of {}): {}", album.path(), attempt, attempts, last.getMessage());
            if (attempt < attempts) {
                try {
                    Thread.sleep(pause.toMillis());
                } catch (InterruptedException e) {
                    Thread.currentThread().interrupt();
                    throw new IOException("interrupted", e);
                }
                pause = pause.multipliedBy(4);
            }
        }
        throw last;
    }

    private Path targetOf(final String path) throws IOException {
        final Path target = root.resolve(path + ".git").normalize();
        if (!target.startsWith(root) || target.equals(root) || path.isBlank() || path.contains("\\"))
            throw new IOException("The path of the album is not allowed: " + path);
        return target;
    }

    private static Repository open(final Path directory) throws IOException {
        return disableAutoGc(new FileRepositoryBuilder().setGitDir(directory.toFile()).setBare().build());
    }

    /**
     * A fetch of JGit may start a garbage collection of the repository afterwards (too many packs or loose objects),
     * which repacks everything in the background: the repack job of the helm chart does that, with its own rules and
     * its lease. Only in memory, the config file of the repository stays as it is.
     */
    static Repository disableAutoGc(final Repository repository) {
        repository.getConfig().setInt("gc", null, "auto", 0);
        repository.getConfig().setInt("gc", null, "autoPackLimit", 0);
        return repository;
    }

    private static AlbumResult result(final AlbumHead album, final Outcome outcome, final String localHead) {
        return new AlbumResult(album.id(), album.path(), outcome, localHead, album.head(), null);
    }

    private static void deleteTree(final Path directory) throws IOException {
        if (!Files.exists(directory))
            return;
        try (var files = Files.walk(directory)) {
            for (final Path file : files.sorted(Comparator.reverseOrder()).toList())
                Files.delete(file);
        }
    }
}

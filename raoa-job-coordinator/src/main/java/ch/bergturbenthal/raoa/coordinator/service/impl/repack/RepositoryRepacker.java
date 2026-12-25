package ch.bergturbenthal.raoa.coordinator.service.impl.repack;

import ch.bergturbenthal.raoa.libs.service.impl.TransferLease;
import java.io.IOException;
import java.io.InterruptedIOException;
import java.io.OutputStream;
import java.nio.channels.ClosedByInterruptException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardCopyOption;
import java.nio.file.attribute.FileTime;
import java.security.MessageDigest;
import java.security.NoSuchAlgorithmException;
import java.text.ParseException;
import java.time.Duration;
import java.time.Instant;
import java.util.ArrayList;
import java.util.Collection;
import java.util.Collections;
import java.util.HashSet;
import java.util.HexFormat;
import java.util.List;
import java.util.Set;
import java.util.UUID;
import java.util.concurrent.ScheduledExecutorService;
import java.util.concurrent.ScheduledFuture;
import java.util.concurrent.TimeUnit;
import java.util.function.Consumer;
import java.util.regex.Pattern;
import java.util.stream.Stream;
import lombok.Builder;
import lombok.Value;
import lombok.extern.slf4j.Slf4j;
import org.eclipse.jgit.errors.CancelledException;
import org.eclipse.jgit.errors.MissingObjectException;
import org.eclipse.jgit.internal.storage.file.FileRepository;
import org.eclipse.jgit.internal.storage.file.GC;
import org.eclipse.jgit.internal.storage.file.Pack;
import org.eclipse.jgit.internal.storage.pack.PackWriter;
import org.eclipse.jgit.lib.EmptyProgressMonitor;
import org.eclipse.jgit.lib.NullProgressMonitor;
import org.eclipse.jgit.lib.ObjectId;
import org.eclipse.jgit.lib.ObjectReader;
import org.eclipse.jgit.lib.StoredConfig;
import org.eclipse.jgit.revwalk.RevObject;
import org.eclipse.jgit.revwalk.RevWalk;
import org.eclipse.jgit.storage.pack.PackConfig;
import org.eclipse.jgit.util.GitTimeParser;

/**
 * Packs one repository, as the script of the repack cron job did, but checks every new pack before the old ones go
 * ({@link PackVerifier}):
 * <ul>
 * <li>full repack (one pack with a bitmap index, the old packs are deleted) when there are more than {@code maxPacks}
 * packs, or packs without a bitmap whose list changed since the last full repack (git config {@code raoa.repackState},
 * the same key as the script, so a change from the script to this class repacks nothing);
 * <li>otherwise the loose objects alone into a new pack (the big pack and its bitmap stay);
 * <li>once per {@code pruneInterval} the unreachable loose objects older than {@code pruneExpire} are deleted (git
 * config {@code raoa.pruneTime}).
 * </ul>
 * The same lock as the script ({@code raoa-repack.lock}, touched every minute) and the same rule for transfers: a
 * repository with a fresh {@code raoa-transfer.*.lease} is left for the next run. A pack that fails the check is
 * deleted, the old packs stay, and the repository is not repacked again until its packs change (like a corrupt old
 * pack, which fails the same way every time).
 */
@Slf4j
public class RepositoryRepacker {
    static final String STATE_SECTION = "raoa";
    static final String REPACK_STATE = "repackState";
    static final String PRUNE_TIME = "pruneTime";
    /** Temporary files of this class in {@code objects/pack} (a dead run leaves them; JGit ignores the names). */
    static final String TEMP_PREFIX = "raoa_tmp_";
    private static final Pattern LOOSE_DIR = Pattern.compile("[0-9a-f]{2}");
    private static final Pattern LOOSE_FILE = Pattern.compile("[0-9a-f]{38}");
    private static final Duration LEASE_GONE = Duration.ofHours(1);
    private static final Duration LOCK_TOUCH = Duration.ofMinutes(1);

    private final Settings settings;
    private final ScheduledExecutorService touchExecutor;
    /** Called with each new pack before it is checked (a test breaks it there). */
    private final Consumer<Path> afterWrite;

    @Value
    @Builder
    public static class Settings {
        @Builder.Default
        int maxPacks = 5;
        @Builder.Default
        String pruneExpire = "1.day.ago";
        @Builder.Default
        Duration pruneInterval = Duration.ofDays(1);
        @Builder.Default
        Duration settleTime = Duration.ofSeconds(2);
    }

    /** What a run did with one repository. */
    public enum Outcome {
        NOTHING_TO_DO, LEFT_FOR_TRANSFER, DONE
    }

    @Value
    @Builder
    public static class Result {
        Outcome outcome;
        boolean full;
        boolean packedNew;
        boolean pruned;
        long checkedObjects;
        int packsBefore;
        long looseBefore;
    }

    public RepositoryRepacker(final Settings settings, final ScheduledExecutorService touchExecutor) {
        this(settings, touchExecutor, pack -> {
        });
    }

    RepositoryRepacker(final Settings settings, final ScheduledExecutorService touchExecutor,
            final Consumer<Path> afterWrite) {
        this.settings = settings;
        this.touchExecutor = touchExecutor;
        this.afterWrite = afterWrite;
    }

    /** The hourly run: everything the repository needs (full repack, new objects, prune). */
    public Result repack(final Path repository, final Instant now) throws IOException {
        return run(repository, now, true);
    }

    /**
     * Right after an import: only the new loose objects into a pack of their own (seconds), so that a paired instance
     * fetches a pack; the full repack and the prune stay with the hourly run.
     */
    public Result packNew(final Path repository, final Instant now) throws IOException {
        return run(repository, now, false);
    }

    private Result run(final Path repository, final Instant now, final boolean scheduled) throws IOException {
        final Path packDir = repository.resolve("objects").resolve("pack");
        final long loose = looseObjects(repository).size();
        final List<String> packs = packNames(packDir);
        final long bitmaps = countFiles(packDir, ".bitmap");
        final String packList = packList(packDir);
        try (FileRepository repo = open(repository)) {
            final StoredConfig config = repo.getConfig();
            // a repository without a bitmap gets one at once (also a new one that has only loose objects); a full
            // repack
            // that failed is tried again only when the packs change
            final boolean full = scheduled && !packList.equals(config.getString(STATE_SECTION, null, REPACK_STATE))
                    && (packs.size() > settings.getMaxPacks() || bitmaps == 0 && (!packs.isEmpty() || loose > 0));
            final boolean packNew = !full && loose > 0;
            final long pruneTime = config.getLong(STATE_SECTION, null, PRUNE_TIME, 0);
            final boolean prune = scheduled && loose > 0
                    && Duration.ofSeconds(now.getEpochSecond() - pruneTime).compareTo(settings.getPruneInterval()) >= 0;
            final Result.ResultBuilder result = Result.builder().packsBefore(packs.size()).looseBefore(loose);
            if (!full && !packNew && !prune)
                return result.outcome(Outcome.NOTHING_TO_DO).build();

            final Path lock = repository.resolve(TransferLease.REPACK_LOCK);
            touch(lock);
            final ScheduledFuture<?> beat = touchExecutor.scheduleWithFixedDelay(() -> {
                try {
                    touch(lock);
                } catch (IOException ex) {
                    log.warn("Cannot touch {}", lock, ex);
                }
            }, LOCK_TOUCH.toSeconds(), LOCK_TOUCH.toSeconds(), TimeUnit.SECONDS);
            try {
                if (!settings.getSettleTime().isZero())
                    Thread.sleep(settings.getSettleTime().toMillis());
                if (transferRunning(repository))
                    return result.outcome(Outcome.LEFT_FOR_TRANSFER).build();
                removeLeftovers(repository, packDir);
                long checked = 0;
                if (full) {
                    checked += repackAll(repository, repo, packDir, packList);
                    result.full(true);
                } else if (packNew) {
                    final long packed = packLoose(repository, repo, packDir);
                    checked += packed;
                    result.packedNew(packed > 0);
                }
                if (prune) {
                    final GC gc = new GC(repo);
                    gc.setExpire(GitTimeParser.parseInstant(settings.getPruneExpire()));
                    gc.prune(Collections.emptySet());
                    config.setLong(STATE_SECTION, null, PRUNE_TIME, now.getEpochSecond());
                    config.save();
                    result.pruned(true);
                }
                return result.outcome(Outcome.DONE).checkedObjects(checked).build();
            } catch (InterruptedException ex) {
                Thread.currentThread().interrupt();
                throw new IOException("interrupted", ex);
            } catch (ParseException ex) {
                throw new IOException("prune-expire " + settings.getPruneExpire() + " is not a git time", ex);
            } finally {
                beat.cancel(false);
                Files.deleteIfExists(lock);
            }
        }
    }

    /** One pack with a bitmap; the old packs are deleted only after the new one passed the check. */
    private long repackAll(final Path repository, final FileRepository repo, final Path packDir, final String packList)
            throws IOException {
        final Set<String> before = new HashSet<>(packNames(packDir));
        final Collection<Pack> written;
        final GC gc = new GC(repo);
        gc.setPackConfig(packConfig(repo));
        // keep every old pack: they go below, once the new one is known to be right
        gc.setPackExpire(Instant.EPOCH);
        // a stop of the coordinator (a deployment) ends the repack at the next object instead of after hours
        gc.setProgressMonitor(new EmptyProgressMonitor() {
            @Override
            public boolean isCancelled() {
                return Thread.currentThread().isInterrupted();
            }
        });
        try {
            written = gc.repack();
        } catch (IOException | RuntimeException ex) {
            if (!interrupted(ex))
                rememberFailure(repo, packList);
            throw ex;
        }
        final List<Path> newPacks = written.stream().map(p -> p.getPackFile().toPath()).toList();
        long checked = 0;
        try {
            for (final Path pack : newPacks) {
                afterWrite.accept(pack);
                checked += PackVerifier.verify(repository, pack);
            }
        } catch (IOException | RuntimeException ex) {
            for (final Path pack : newPacks)
                if (!before.contains(pack.getFileName().toString()))
                    deletePack(pack);
            if (!interrupted(ex))
                rememberFailure(repo, packList(packDir));
            throw ex;
        }
        final Set<String> kept = new HashSet<>();
        newPacks.forEach(p -> kept.add(p.getFileName().toString()));
        for (final String old : before)
            if (!kept.contains(old) && !Files.exists(packDir.resolve(old.replaceFirst("\\.pack$", ".keep"))))
                deletePack(packDir.resolve(old));
        gc.prunePacked();
        final StoredConfig config = repo.getConfig();
        config.setString(STATE_SECTION, null, REPACK_STATE, packList(packDir));
        config.save();
        return checked;
    }

    /** The loose objects into a pack of their own, checked before it is moved in and the loose objects go. */
    private long packLoose(final Path repository, final FileRepository repo, final Path packDir) throws IOException {
        final List<ObjectId> loose = looseObjects(repository);
        if (loose.isEmpty())
            return 0;
        final String temp = TEMP_PREFIX + UUID.randomUUID();
        final Path tempPack = packDir.resolve(temp + ".pack");
        final Path tempIndex = packDir.resolve(temp + ".idx");
        final ObjectId name;
        try (ObjectReader reader = repo.newObjectReader();
                RevWalk walk = new RevWalk(reader);
                PackWriter writer = new PackWriter(packConfig(repo), reader)) {
            final List<RevObject> objects = new ArrayList<>();
            for (final ObjectId id : loose) {
                try {
                    objects.add(walk.parseAny(id));
                } catch (MissingObjectException ex) {
                    // pruned or packed meanwhile by another process
                }
            }
            if (objects.isEmpty())
                return 0;
            writer.preparePack(objects.iterator());
            try (OutputStream out = Files.newOutputStream(tempPack)) {
                writer.writePack(NullProgressMonitor.INSTANCE, NullProgressMonitor.INSTANCE, out);
            }
            try (OutputStream out = Files.newOutputStream(tempIndex)) {
                writer.writeIndex(out);
            }
            name = writer.computeName();
        }
        final Path pack = packDir.resolve("pack-" + name.name() + ".pack");
        final Path index = packDir.resolve("pack-" + name.name() + ".idx");
        try {
            if (Files.exists(pack)) {
                // the same objects are packed already (a run that died after the move)
                return 0;
            }
            // checked under its final name (the check finds the index next to it), but in a directory of its own
            final Path checkDir = repository.resolve(PackVerifier.VERIFY_DIR + "-new");
            PackVerifier.deleteTree(checkDir);
            Files.createDirectories(checkDir);
            final long checked;
            try {
                final Path checkPack = checkDir.resolve(pack.getFileName());
                Files.move(tempPack, checkPack);
                Files.move(tempIndex, checkDir.resolve(index.getFileName()));
                afterWrite.accept(checkPack);
                checked = PackVerifier.verify(repository, checkPack);
                // the pack first: JGit takes a pack when it finds its index
                Files.move(checkPack, pack, StandardCopyOption.ATOMIC_MOVE);
                Files.move(checkDir.resolve(index.getFileName()), index, StandardCopyOption.ATOMIC_MOVE);
            } finally {
                PackVerifier.deleteTree(checkDir);
            }
            new GC(repo).prunePacked();
            return checked;
        } finally {
            Files.deleteIfExists(tempPack);
            Files.deleteIfExists(tempIndex);
        }
    }

    private static PackConfig packConfig(final FileRepository repo) {
        final PackConfig config = new PackConfig(repo);
        // photos and videos are compressed already: searching deltas only costs time (existing deltas are kept)
        config.setDeltaCompress(false);
        config.setBuildBitmaps(true);
        return config;
    }

    /**
     * A repack that was stopped (the coordinator shuts down) did not fail: it is tried again at the next run, not only
     * when the packs change.
     */
    static boolean interrupted(final Throwable failure) {
        if (Thread.currentThread().isInterrupted())
            return true;
        for (Throwable t = failure; t != null; t = t.getCause())
            if (t instanceof InterruptedException || t instanceof InterruptedIOException
                    || t instanceof ClosedByInterruptException || t instanceof CancelledException)
                return true;
        return false;
    }

    /** Not again until the packs change: a corrupt object fails the same way every time, after hours of reading. */
    private static void rememberFailure(final FileRepository repo, final String packList) throws IOException {
        final StoredConfig config = repo.getConfig();
        config.setString(STATE_SECTION, null, REPACK_STATE, packList);
        config.save();
    }

    private static boolean transferRunning(final Path repository) throws IOException {
        final Instant now = Instant.now();
        boolean running = false;
        try (Stream<Path> files = Files.list(repository)) {
            for (final Path file : files.toList()) {
                final String name = file.getFileName().toString();
                if (!name.startsWith(TransferLease.LEASE_PREFIX) || !name.endsWith(TransferLease.LEASE_SUFFIX))
                    continue;
                final Instant touched = Files.getLastModifiedTime(file).toInstant();
                if (touched.isBefore(now.minus(LEASE_GONE)))
                    Files.deleteIfExists(file);
                else if (touched.isAfter(now.minus(TransferLease.STALE)))
                    running = true;
            }
        }
        return running;
    }

    /** What a dead run left: half written packs of git ({@code tmp_*}), of JGit's gc and of this class. */
    private static void removeLeftovers(final Path repository, final Path packDir) throws IOException {
        PackVerifier.deleteTree(repository.resolve(PackVerifier.VERIFY_DIR));
        PackVerifier.deleteTree(repository.resolve(PackVerifier.VERIFY_DIR + "-new"));
        if (!Files.isDirectory(packDir))
            return;
        try (Stream<Path> files = Files.list(packDir)) {
            for (final Path file : files.toList()) {
                final String name = file.getFileName().toString();
                if (name.startsWith("tmp_pack_") || name.startsWith("tmp_idx_") || name.startsWith(TEMP_PREFIX)
                        || (name.startsWith("gc_") && name.endsWith("_tmp")))
                    Files.deleteIfExists(file);
            }
        }
    }

    private static void deletePack(final Path pack) throws IOException {
        final String base = pack.getFileName().toString().replaceFirst("\\.pack$", "");
        // the index first: without it JGit does not take the pack any more
        for (final String ext : List.of(".idx", ".pack", ".bitmap", ".rev", ".mtimes", ".promisor"))
            Files.deleteIfExists(pack.resolveSibling(base + ext));
    }

    static List<ObjectId> looseObjects(final Path repository) throws IOException {
        final Path objects = repository.resolve("objects");
        final List<ObjectId> result = new ArrayList<>();
        if (!Files.isDirectory(objects))
            return result;
        try (Stream<Path> dirs = Files.list(objects)) {
            for (final Path dir : dirs.toList()) {
                final String prefix = dir.getFileName().toString();
                if (!LOOSE_DIR.matcher(prefix).matches() || !Files.isDirectory(dir))
                    continue;
                try (Stream<Path> files = Files.list(dir)) {
                    for (final Path file : files.toList()) {
                        final String rest = file.getFileName().toString();
                        if (LOOSE_FILE.matcher(rest).matches())
                            result.add(ObjectId.fromString(prefix + rest));
                    }
                }
            }
        }
        return result;
    }

    static List<String> packNames(final Path packDir) throws IOException {
        if (!Files.isDirectory(packDir))
            return List.of();
        try (Stream<Path> files = Files.list(packDir)) {
            return files.map(f -> f.getFileName().toString()).filter(n -> n.startsWith("pack-") && n.endsWith(".pack"))
                    .sorted().toList();
        }
    }

    private static long countFiles(final Path packDir, final String suffix) throws IOException {
        if (!Files.isDirectory(packDir))
            return 0;
        try (Stream<Path> files = Files.list(packDir)) {
            return files.filter(f -> f.getFileName().toString().endsWith(suffix)).count();
        }
    }

    /**
     * The file names in {@code objects/pack} as the script saw them ({@code ls | grep -v '^tmp_' | md5sum}): md5 of the
     * sorted names, each followed by a new line.
     */
    static String packList(final Path packDir) throws IOException {
        final List<String> names;
        if (Files.isDirectory(packDir)) {
            try (Stream<Path> files = Files.list(packDir)) {
                names = files.map(f -> f.getFileName().toString())
                        .filter(n -> !n.startsWith("tmp_") && !n.startsWith(TEMP_PREFIX)).sorted().toList();
            }
        } else {
            names = List.of();
        }
        try {
            final MessageDigest md5 = MessageDigest.getInstance("MD5");
            for (final String name : names)
                md5.update((name + "\n").getBytes(StandardCharsets.UTF_8));
            return HexFormat.of().formatHex(md5.digest());
        } catch (NoSuchAlgorithmException ex) {
            throw new IllegalStateException(ex);
        }
    }

    private static FileRepository open(final Path repository) throws IOException {
        return new FileRepository(repository.toFile());
    }

    private static void touch(final Path file) throws IOException {
        if (!Files.exists(file))
            Files.createFile(file);
        Files.setLastModifiedTime(file, FileTime.from(Instant.now()));
    }
}

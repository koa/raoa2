package ch.bergturbenthal.raoa.coordinator.service.impl.repack;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import ch.bergturbenthal.raoa.libs.service.impl.StoredObjectCheck;
import ch.bergturbenthal.raoa.libs.service.impl.TransferLease;
import java.io.IOException;
import java.io.RandomAccessFile;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.attribute.FileTime;
import java.time.Duration;
import java.time.Instant;
import java.util.ArrayList;
import java.util.List;
import java.util.Random;
import java.util.concurrent.Executors;
import java.util.concurrent.ScheduledExecutorService;
import java.util.function.Consumer;
import org.eclipse.jgit.internal.storage.file.FileRepository;
import org.eclipse.jgit.lib.CommitBuilder;
import org.eclipse.jgit.lib.Constants;
import org.eclipse.jgit.lib.FileMode;
import org.eclipse.jgit.lib.ObjectId;
import org.eclipse.jgit.lib.ObjectInserter;
import org.eclipse.jgit.lib.ObjectReader;
import org.eclipse.jgit.lib.PersonIdent;
import org.eclipse.jgit.lib.RefUpdate;
import org.eclipse.jgit.lib.TreeFormatter;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

/** The repack of one repository with real repositories, and the check of every new pack before the old ones go. */
class RepositoryRepackerTest {
    private static final RepositoryRepacker.Settings SETTINGS = RepositoryRepacker.Settings.builder()
            .settleTime(Duration.ZERO).build();

    @TempDir
    Path dir;
    private Path repository;
    private ScheduledExecutorService touch;
    private final Random random = new Random(1);
    private final List<ObjectId> objects = new ArrayList<>();
    private ObjectId head;

    @BeforeEach
    void setUp() throws IOException {
        repository = dir.resolve("album.git");
        try (FileRepository repo = new FileRepository(repository.toFile())) {
            repo.create(true);
        }
        touch = Executors.newSingleThreadScheduledExecutor();
    }

    @AfterEach
    void tearDown() {
        touch.shutdownNow();
    }

    /**
     * A commit with a new photo (300 KB of random bytes, stored as a loose object like an import of the coordinator).
     */
    private void commit() throws IOException {
        try (FileRepository repo = new FileRepository(repository.toFile());
                ObjectInserter inserter = repo.newObjectInserter()) {
            final byte[] photo = new byte[300_000];
            random.nextBytes(photo);
            final ObjectId blob = inserter.insert(Constants.OBJ_BLOB, photo);
            final TreeFormatter tree = new TreeFormatter();
            tree.append("photo" + objects.size() + ".jpg", FileMode.REGULAR_FILE, blob);
            final ObjectId treeId = inserter.insert(tree);
            final CommitBuilder commit = new CommitBuilder();
            commit.setTreeId(treeId);
            if (head != null)
                commit.setParentId(head);
            final PersonIdent ident = new PersonIdent("t", "t@example.org");
            commit.setAuthor(ident);
            commit.setCommitter(ident);
            commit.setMessage("photo");
            final ObjectId commitId = inserter.insert(commit);
            inserter.flush();
            final RefUpdate update = repo.updateRef("refs/heads/master");
            update.setNewObjectId(commitId);
            update.setForceUpdate(true);
            update.update();
            objects.add(blob);
            objects.add(treeId);
            objects.add(commitId);
            head = commitId;
        }
    }

    private RepositoryRepacker repacker(final Consumer<Path> afterWrite) {
        return new RepositoryRepacker(SETTINGS, touch, afterWrite);
    }

    private RepositoryRepacker.Result repack() throws IOException {
        return repacker(p -> {
        }).repack(repository, Instant.now());
    }

    private List<String> packs() throws IOException {
        return RepositoryRepacker.packNames(repository.resolve("objects").resolve("pack"));
    }

    private long bitmaps() throws IOException {
        try (var files = Files.list(repository.resolve("objects").resolve("pack"))) {
            return files.filter(f -> f.toString().endsWith(".bitmap")).count();
        }
    }

    /** Every object of every commit is there and has the content of its id. */
    private void assertAllObjectsReadable() throws IOException {
        try (FileRepository repo = new FileRepository(repository.toFile());
                ObjectReader reader = repo.newObjectReader()) {
            for (final ObjectId id : objects)
                assertTrue(StoredObjectCheck.matches(reader.open(id), id), id.name());
        }
    }

    /** Flips one bit in the middle of the pack, in the data of a photo. */
    private static void flipBit(final Path pack) {
        // JGit writes its packs read only
        pack.toFile().setWritable(true);
        try (RandomAccessFile file = new RandomAccessFile(pack.toFile(), "rw")) {
            final long position = file.length() / 2;
            file.seek(position);
            final int value = file.read();
            file.seek(position);
            file.write(value ^ 0x04);
        } catch (IOException ex) {
            throw new IllegalStateException(ex);
        }
    }

    @Test
    void aNewRepositoryGetsABitmapAtOnce() throws IOException {
        commit();
        assertEquals(3, RepositoryRepacker.looseObjects(repository).size());
        final RepositoryRepacker.Result result = repack();
        assertEquals(RepositoryRepacker.Outcome.DONE, result.getOutcome());
        assertTrue(result.isFull());
        assertEquals(3, result.getCheckedObjects());
        assertEquals(1, packs().size());
        assertEquals(1, bitmaps());
        assertEquals(0, RepositoryRepacker.looseObjects(repository).size());
        assertAllObjectsReadable();
        assertEquals(RepositoryRepacker.Outcome.NOTHING_TO_DO, repack().getOutcome());
    }

    @Test
    void packsTheNewLooseObjectsOnTheirOwn() throws IOException {
        commit();
        repack();
        final List<String> big = packs();
        commit();
        commit();
        assertEquals(6, RepositoryRepacker.looseObjects(repository).size());
        final RepositoryRepacker.Result result = repack();
        assertEquals(RepositoryRepacker.Outcome.DONE, result.getOutcome());
        assertTrue(result.isPackedNew());
        assertFalse(result.isFull());
        assertEquals(6, result.getCheckedObjects());
        assertEquals(2, packs().size());
        assertTrue(packs().containsAll(big), "the big pack stays");
        assertEquals(1, bitmaps());
        assertEquals(0, RepositoryRepacker.looseObjects(repository).size());
        assertAllObjectsReadable();
        assertFalse(Files.exists(repository.resolve(TransferLease.REPACK_LOCK)), "the lock is removed");
        assertEquals(RepositoryRepacker.Outcome.NOTHING_TO_DO, repack().getOutcome());
    }

    @Test
    void repacksEverythingIntoOnePackWithABitmapWhenThereAreTooMany() throws IOException {
        for (int i = 0; i < 6; i++) {
            commit();
            repack();
        }
        assertEquals(6, packs().size());
        final RepositoryRepacker.Result result = repack();
        assertTrue(result.isFull());
        assertEquals(18, result.getCheckedObjects());
        assertEquals(1, packs().size());
        assertEquals(1, bitmaps());
        assertAllObjectsReadable();
        // one pack with a bitmap: nothing to do any more
        assertEquals(RepositoryRepacker.Outcome.NOTHING_TO_DO, repack().getOutcome());
    }

    @Test
    void aNewFullPackWithAFlippedBitIsDroppedAndTheOldPacksStay() throws IOException {
        for (int i = 0; i < 6; i++) {
            commit();
            repack();
        }
        final List<String> before = packs();
        final RepositoryRepacker broken = repacker(RepositoryRepackerTest::flipBit);
        assertThrows(PackVerifier.CorruptPackException.class, () -> broken.repack(repository, Instant.now()));
        assertEquals(before, packs(), "the old packs stay, the broken new one is gone");
        assertAllObjectsReadable();
        assertFalse(Files.exists(repository.resolve(PackVerifier.VERIFY_DIR)));
        assertFalse(Files.exists(repository.resolve(TransferLease.REPACK_LOCK)));
        // remembered: not again every hour while the packs stay the same
        assertEquals(RepositoryRepacker.Outcome.NOTHING_TO_DO, repack().getOutcome());
        // the packs change (a new commit is packed): the full repack is tried again and succeeds
        commit();
        repack();
        assertTrue(repack().isFull());
        assertEquals(1, packs().size());
        assertAllObjectsReadable();
    }

    @Test
    void aStoppedFullRepackIsTriedAgainAtTheNextRun() throws IOException {
        for (int i = 0; i < 6; i++) {
            commit();
            repack();
        }
        final List<String> before = packs();
        final RepositoryRepacker stopped = repacker(pack -> {
            // the coordinator shuts down while the new pack is checked
            Thread.currentThread().interrupt();
            throw new IllegalStateException("stopped");
        });
        try {
            assertThrows(IllegalStateException.class, () -> stopped.repack(repository, Instant.now()));
        } finally {
            Thread.interrupted();
        }
        assertEquals(before, packs());
        assertTrue(repack().isFull(), "not remembered as failed");
        assertEquals(1, packs().size());
        assertAllObjectsReadable();
    }

    @Test
    void newObjectsInAPackWithAFlippedBitStayLoose() throws IOException {
        commit();
        repack();
        final List<String> big = packs();
        commit();
        final RepositoryRepacker broken = repacker(RepositoryRepackerTest::flipBit);
        assertThrows(PackVerifier.CorruptPackException.class, () -> broken.repack(repository, Instant.now()));
        assertEquals(big, packs());
        assertEquals(3, RepositoryRepacker.looseObjects(repository).size());
        try (var files = Files.list(repository.resolve("objects").resolve("pack"))) {
            assertEquals(3, files.count(), "no temporary file is left (pack, index, bitmap)");
        }
        assertFalse(Files.exists(repository.resolve(PackVerifier.VERIFY_DIR + "-new")));
        assertAllObjectsReadable();
        assertTrue(repack().isPackedNew());
        assertAllObjectsReadable();
    }

    @Test
    void aRepositoryWithATransferIsLeftForTheNextRun() throws IOException {
        commit();
        final Path lease = repository.resolve(TransferLease.LEASE_PREFIX + "viewer-1" + TransferLease.LEASE_SUFFIX);
        Files.createFile(lease);
        assertEquals(RepositoryRepacker.Outcome.LEFT_FOR_TRANSFER, repack().getOutcome());
        assertEquals(3, RepositoryRepacker.looseObjects(repository).size());
        assertFalse(Files.exists(repository.resolve(TransferLease.REPACK_LOCK)));
        // a lease of a process that died long ago is removed and does not count
        Files.setLastModifiedTime(lease, FileTime.from(Instant.now().minus(Duration.ofHours(2))));
        assertEquals(RepositoryRepacker.Outcome.DONE, repack().getOutcome());
        assertFalse(Files.exists(lease));
    }

    @Test
    void prunesOldUnreachableObjectsOncePerInterval() throws IOException {
        commit();
        final ObjectId orphan;
        try (FileRepository repo = new FileRepository(repository.toFile());
                ObjectInserter inserter = repo.newObjectInserter()) {
            orphan = inserter.insert(Constants.OBJ_BLOB, "nobody refers to me".getBytes());
            inserter.flush();
        }
        final Path orphanFile = repository.resolve("objects").resolve(orphan.name().substring(0, 2))
                .resolve(orphan.name().substring(2));
        Files.setLastModifiedTime(orphanFile, FileTime.from(Instant.now().minus(Duration.ofDays(3))));
        final RepositoryRepacker.Result result = repack();
        assertTrue(result.isPruned());
        assertFalse(Files.exists(orphanFile), "pruned");
        assertAllObjectsReadable();
    }

    @Test
    void leftoversOfADeadRunAreRemoved() throws IOException {
        commit();
        final Path packDir = repository.resolve("objects").resolve("pack");
        Files.createDirectories(packDir);
        final Path gitLeftover = Files.writeString(packDir.resolve("tmp_pack_abc"), "half");
        final Path ownLeftover = Files.writeString(packDir.resolve(RepositoryRepacker.TEMP_PREFIX + "x.pack"), "half");
        Files.createDirectories(repository.resolve(PackVerifier.VERIFY_DIR).resolve("objects"));
        repack();
        assertFalse(Files.exists(gitLeftover));
        assertFalse(Files.exists(ownLeftover));
        assertFalse(Files.exists(repository.resolve(PackVerifier.VERIFY_DIR)));
    }

    @Test
    void thePackListIsTheOneOfTheScript() throws IOException {
        final Path packDir = Files.createDirectories(dir.resolve("p"));
        Files.writeString(packDir.resolve("pack-b.pack"), "");
        Files.writeString(packDir.resolve("pack-a.idx"), "");
        Files.writeString(packDir.resolve("tmp_pack_x"), "");
        // printf 'pack-a.idx\npack-b.pack\n' | md5sum
        assertEquals("7d954705f26c6ead742fd12740eb0d07", RepositoryRepacker.packList(packDir));
    }

    @Test
    void findsTheRepositoriesAsTheScriptDid() throws IOException {
        final Path root = dir.resolve("data");
        Files.createDirectories(root.resolve(".meta.git"));
        Files.createDirectories(root.resolve("Pferde/2025/Selestat 2025.git/objects"));
        Files.createDirectories(root.resolve("Pferde/2025/Neu.git-partial/objects"));
        Files.createDirectories(root.resolve("Ferien.git"));
        Files.createDirectories(root.resolve(".hidden/x.git"));
        assertEquals(List.of(root.resolve(".meta.git"), root.resolve("Ferien.git"),
                root.resolve("Pferde/2025/Selestat 2025.git")), RepackService.findRepositories(root));
    }
}

package ch.bergturbenthal.raoa.coordinator.service.impl.repack;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import ch.bergturbenthal.raoa.libs.service.impl.StoredObjectCheck;
import java.io.IOException;
import java.io.InputStream;
import java.io.RandomAccessFile;
import java.nio.file.Files;
import java.nio.file.Path;
import java.time.Duration;
import java.time.Instant;
import java.util.ArrayList;
import java.util.List;
import java.util.SplittableRandom;
import java.util.concurrent.Executors;
import java.util.concurrent.ScheduledExecutorService;
import org.eclipse.jgit.internal.storage.file.FileRepository;
import org.eclipse.jgit.internal.storage.file.PackIndex;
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
import org.junit.jupiter.api.condition.EnabledIfSystemProperty;
import org.junit.jupiter.api.io.TempDir;

/**
 * Objects of more than 4 GB (a few videos of the albums are): sizes and pack offsets beyond 32 bits, nothing read into
 * one array. Needs about 20 GB of disk and minutes, so it runs only with {@code -Draoa.bigObjectTest=true}.
 */
@EnabledIfSystemProperty(named = "raoa.bigObjectTest", matches = "true")
class BigObjectRepackTest {
    private static final long BIG = 4L * 1024 * 1024 * 1024 + 300L * 1024 * 1024;

    @TempDir
    Path dir;
    private Path repository;
    private ScheduledExecutorService touch;
    private final List<ObjectId> objects = new ArrayList<>();
    private ObjectId head;
    private int files;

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

    /** Random bytes (a video does not compress), made on the fly. */
    private static InputStream randomBytes(final long size, final long seed) {
        return new InputStream() {
            private final SplittableRandom random = new SplittableRandom(seed);
            private long left = size;

            @Override
            public int read() {
                final byte[] one = new byte[1];
                return read(one, 0, 1) < 0 ? -1 : one[0] & 0xff;
            }

            @Override
            public int read(final byte[] b, final int off, final int len) {
                if (left == 0)
                    return -1;
                final int count = (int) Math.min(len, left);
                for (int i = 0; i < count; i += 8) {
                    final long value = random.nextLong();
                    for (int j = 0; j < 8 && i + j < count; j++)
                        b[off + i + j] = (byte) (value >>> (8 * j));
                }
                left -= count;
                return count;
            }
        };
    }

    private void commit(final long size, final long seed) throws IOException {
        try (FileRepository repo = new FileRepository(repository.toFile());
                ObjectInserter inserter = repo.newObjectInserter()) {
            final ObjectId blob = inserter.insert(Constants.OBJ_BLOB, size, randomBytes(size, seed));
            final TreeFormatter tree = new TreeFormatter();
            tree.append("video" + files++ + ".mp4", FileMode.REGULAR_FILE, blob);
            final ObjectId treeId = inserter.insert(tree);
            final CommitBuilder commit = new CommitBuilder();
            commit.setTreeId(treeId);
            if (head != null)
                commit.setParentId(head);
            final PersonIdent ident = new PersonIdent("t", "t@example.org");
            commit.setAuthor(ident);
            commit.setCommitter(ident);
            commit.setMessage("video");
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

    private RepositoryRepacker repacker(final int maxPacks, final java.util.function.Consumer<Path> afterWrite) {
        return new RepositoryRepacker(
                RepositoryRepacker.Settings.builder().settleTime(Duration.ZERO).maxPacks(maxPacks).build(), touch,
                afterWrite);
    }

    private void assertAllObjectsReadable() throws IOException {
        try (FileRepository repo = new FileRepository(repository.toFile());
                ObjectReader reader = repo.newObjectReader()) {
            for (final ObjectId id : objects)
                assertTrue(StoredObjectCheck.matches(reader.open(id), id), id.name());
            assertEquals(BIG, reader.getObjectSize(objects.get(0), Constants.OBJ_BLOB));
        }
    }

    private long largestOffset() throws IOException {
        long max = 0;
        try (var list = Files.list(repository.resolve("objects").resolve("pack"))) {
            for (final Path idx : list.filter(p -> p.toString().endsWith(".idx")).toList())
                for (final PackIndex.MutableEntry entry : PackIndex.open(idx.toFile()))
                    max = Math.max(max, entry.getOffset());
        }
        return max;
    }

    /** Flips one bit near the end of the pack, after the first 4 GB. */
    private static void flipLateBit(final Path pack) {
        pack.toFile().setWritable(true);
        try (RandomAccessFile file = new RandomAccessFile(pack.toFile(), "rw")) {
            final long position = file.length() - 1024 * 1024;
            file.seek(position);
            final int value = file.read();
            file.seek(position);
            file.write(value ^ 0x04);
        } catch (IOException ex) {
            throw new IllegalStateException(ex);
        }
    }

    @Test
    void packsChecksAndRepacksObjectsOfMoreThanFourGigabytes() throws IOException {
        // a loose object of more than 4 GB, packed at once (no bitmap yet)
        commit(BIG, 1);
        final RepositoryRepacker.Result first = repacker(5, p -> {
        }).repack(repository, Instant.now());
        assertTrue(first.isFull());
        assertEquals(3, first.getCheckedObjects());
        assertAllObjectsReadable();

        // a second big video packed on its own; then the full repack puts it behind the first: offsets beyond 4 GB
        commit(BIG, 2);
        assertTrue(repacker(5, p -> {
        }).repack(repository, Instant.now()).isPackedNew());
        assertAllObjectsReadable();

        // a bit flipped after the first 4 GB of the new full pack is found, the old packs stay
        final List<String> before = RepositoryRepacker.packNames(repository.resolve("objects").resolve("pack"));
        assertThrows(PackVerifier.CorruptPackException.class,
                () -> repacker(1, BigObjectRepackTest::flipLateBit).repack(repository, Instant.now()));
        assertEquals(before, RepositoryRepacker.packNames(repository.resolve("objects").resolve("pack")));
        assertAllObjectsReadable();

        // the packs change, the full repack runs again and succeeds
        commit(1000, 3);
        repacker(5, p -> {
        }).repack(repository, Instant.now());
        final RepositoryRepacker.Result full = repacker(1, p -> {
        }).repack(repository, Instant.now());
        assertTrue(full.isFull());
        assertEquals(1, RepositoryRepacker.packNames(repository.resolve("objects").resolve("pack")).stream()
                .filter(n -> n.endsWith(".pack")).count());
        assertTrue(largestOffset() > 4L * 1024 * 1024 * 1024, "an object lies beyond 4 GB in the pack");
        assertAllObjectsReadable();
    }
}

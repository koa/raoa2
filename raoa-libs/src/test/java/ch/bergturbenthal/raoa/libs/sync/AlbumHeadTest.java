package ch.bergturbenthal.raoa.libs.sync;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;

import ch.bergturbenthal.raoa.libs.properties.Properties;
import ch.bergturbenthal.raoa.libs.service.impl.BareAlbumList;
import ch.bergturbenthal.raoa.libs.service.impl.ExecutorAsyncService;
import io.micrometer.core.instrument.simple.SimpleMeterRegistry;
import java.io.File;
import java.nio.file.Files;
import java.nio.file.Path;
import java.time.Duration;
import java.util.List;
import java.util.Map;
import java.util.Optional;
import java.util.UUID;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.stream.Collectors;
import org.eclipse.jgit.api.Git;
import org.eclipse.jgit.lib.CommitBuilder;
import org.eclipse.jgit.lib.PersonIdent;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;

class AlbumHeadTest {
    private Path root;
    private ExecutorService executor;
    private BareAlbumList albumList;
    private String expectedHead;

    @BeforeEach
    void setUp() throws Exception {
        root = Files.createTempDirectory("heads");
        Git.init().setDirectory(root.resolve(".meta.git").toFile()).setBare(true).call().close();
        final Properties properties = new Properties(root.toFile(), new File(root.toFile(), "thumbnails"),
                new File(root.toFile(), "import"));
        executor = Executors.newFixedThreadPool(4);
        final SimpleMeterRegistry registry = new SimpleMeterRegistry();
        albumList = new BareAlbumList(properties, registry, new ExecutorAsyncService(executor, Optional.of(registry)));
    }

    @AfterEach
    void tearDown() throws Exception {
        executor.shutdownNow();
        executor.awaitTermination(10, java.util.concurrent.TimeUnit.SECONDS);
        try (var files = Files.walk(root)) {
            files.sorted(java.util.Comparator.reverseOrder()).map(Path::toFile).forEach(File::delete);
        }
    }

    @Test
    void offersOnlyAlbumsOfTheIndexWithTheTimestampTheyAreSortedBy() {
        final java.time.Instant lastCommit = java.time.Instant.parse("2026-12-20T00:00:00Z");
        final java.time.Instant albumTime = java.time.Instant.parse("2014-06-01T12:00:00Z");
        final UUID old = UUID.randomUUID();
        final UUID unread = UUID.randomUUID();
        final UUID withoutPhotos = UUID.randomUUID();
        final UUID meta = UUID.randomUUID();
        final Map<UUID, java.time.Instant> index = new java.util.HashMap<>();
        index.put(old, albumTime);
        index.put(withoutPhotos, null);

        final List<AlbumHead> heads = AlbumHead.offered(List.of(new AlbumHead(old, "2014/old", "a", lastCommit),
                new AlbumHead(unread, "2026/unread", "b", lastCommit),
                new AlbumHead(withoutPhotos, "2026/empty", "c", lastCommit),
                new AlbumHead(meta, ".meta", "d", lastCommit)), index);

        assertEquals(List.of(old, withoutPhotos, meta), heads.stream().map(AlbumHead::id).toList(),
                "the album that the poller has not read is not offered");
        assertEquals(albumTime, heads.get(0).age(), "the timestamp, not the last commit");
        // no photos, no time: the last commit counts; the metadata repository is not in the index and is offered
        assertNull(heads.get(1).albumTime());
        assertEquals(lastCommit, heads.get(1).age());
        assertEquals(lastCommit, heads.get(2).age());
    }

    @Test
    void tellsPathAndHeadOfEveryAlbum() throws Exception {
        final UUID empty = albumList.createAlbum(List.of("2024", "empty")).block(Duration.ofSeconds(30));
        final UUID written = albumList.createAlbum(List.of("2024", "written")).block(Duration.ofSeconds(30));
        try (Git git = Git.open(root.resolve("2024/written.git").toFile())) {
            // a further commit on master with the tree of the one before (the metadata file has to stay readable)
            final var repository = git.getRepository();
            final var old = repository.resolve("refs/heads/master");
            final var inserter = repository.newObjectInserter();
            final var commit = new CommitBuilder();
            try (var walk = new org.eclipse.jgit.revwalk.RevWalk(repository)) {
                commit.setTreeId(walk.parseCommit(old).getTree());
            }
            commit.setParentId(old);
            final var who = new PersonIdent("t", "t@example.org");
            commit.setAuthor(who);
            commit.setCommitter(who);
            commit.setMessage("second");
            final var commitId = inserter.insert(commit);
            inserter.flush();
            final var update = repository.updateRef("refs/heads/master");
            update.setNewObjectId(commitId);
            update.update();
            expectedHead = commitId.name();
            albumList.resetCache();
        }

        final Map<UUID, AlbumHead> heads = AlbumHead.Reader.read(albumList).collectList().block(Duration.ofSeconds(30))
                .stream().collect(Collectors.toMap(AlbumHead::id, h -> h));

        assertEquals("2024/empty", heads.get(empty).path());
        // a new album has a commit already: the one that wrote its metadata
        assertNotNull(heads.get(empty).head());
        assertNotNull(heads.get(empty).headTime());
        assertEquals("2024/written", heads.get(written).path());
        assertNotNull(heads.get(written).head());
        assertEquals(expectedHead, heads.get(written).head());
        assertNotNull(heads.get(written).headTime());
        assertEquals(3, heads.size(), heads.keySet().toString());
        // the album timestamp comes from the index of the instance, not from the disk
        assertEquals(null, heads.get(written).albumTime());
        assertEquals(heads.get(written).headTime(), heads.get(written).age());
        final java.time.Instant sorted = java.time.Instant.parse("2014-06-01T00:00:00Z");
        assertEquals(sorted, heads.get(written).withAlbumTime(sorted).age());
        assertEquals(".meta",
                heads.values().stream().map(AlbumHead::path).filter(p -> p.startsWith(".")).findFirst().orElse(null));
    }

    @Test
    void tellsWhichAlbumTheRepackJobWorksOn() throws Exception {
        final UUID busy = albumList.createAlbum(List.of("2024", "busy")).block(Duration.ofSeconds(30));
        final UUID idle = albumList.createAlbum(List.of("2024", "idle")).block(Duration.ofSeconds(30));
        final Path lock = root.resolve("2024/busy.git")
                .resolve(ch.bergturbenthal.raoa.libs.service.impl.TransferLease.REPACK_LOCK);
        Files.writeString(lock, "");
        Map<UUID, AlbumHead> heads = AlbumHead.Reader.read(albumList).collectList().block(Duration.ofSeconds(30))
                .stream().collect(Collectors.toMap(AlbumHead::id, h -> h));
        assertEquals(true, heads.get(busy).beingRepacked());
        assertEquals(false, heads.get(idle).beingRepacked());

        // a lock that nobody touches any more is the leftover of a job that is gone
        Files.setLastModifiedTime(lock, java.nio.file.attribute.FileTime.from(java.time.Instant.now()
                .minus(ch.bergturbenthal.raoa.libs.service.impl.TransferLease.STALE).minusSeconds(60)));
        heads = AlbumHead.Reader.read(albumList).collectList().block(Duration.ofSeconds(30)).stream()
                .collect(Collectors.toMap(AlbumHead::id, h -> h));
        assertEquals(false, heads.get(busy).beingRepacked());
    }

    @Test
    void anInstanceThatDoesNotTellCountsAsNotRepacking() {
        assertEquals(false, new AlbumHead(UUID.randomUUID(), "a", "b", java.time.Instant.now()).beingRepacked());
        assertEquals(true,
                new AlbumHead(UUID.randomUUID(), "a", "b", java.time.Instant.now(), true, null).beingRepacked());
    }
}

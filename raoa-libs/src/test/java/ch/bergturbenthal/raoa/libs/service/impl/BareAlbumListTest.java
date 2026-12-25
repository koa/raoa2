package ch.bergturbenthal.raoa.libs.service.impl;

import ch.bergturbenthal.raoa.libs.properties.Properties;
import ch.bergturbenthal.raoa.libs.service.AlbumList;
import io.micrometer.core.instrument.simple.SimpleMeterRegistry;
import org.eclipse.jgit.api.Git;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;

import java.io.File;
import java.nio.file.Files;
import java.nio.file.Path;
import java.time.Duration;
import java.util.List;
import java.util.Optional;
import java.util.UUID;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.stream.Collectors;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

class BareAlbumListTest {
    private Path root;
    private ExecutorService executor;
    private SimpleMeterRegistry meterRegistry;
    private BareAlbumList albumList;

    @BeforeEach
    void setUp() throws Exception {
        root = Files.createTempDirectory("albums");
        Git.init().setDirectory(root.resolve(".meta.git").toFile()).setBare(true).call().close();
        final Properties properties = new Properties(root.toFile(), new File(root.toFile(), "thumbnails"),
                new File(root.toFile(), "import"));
        executor = Executors.newFixedThreadPool(4);
        meterRegistry = new SimpleMeterRegistry();
        albumList = new BareAlbumList(properties, meterRegistry,
                new ExecutorAsyncService(executor, Optional.of(meterRegistry)));
    }

    @AfterEach
    void tearDown() throws Exception {
        executor.shutdownNow();
        // a scan that is still running may create or remove files while the directory is deleted
        executor.awaitTermination(10, java.util.concurrent.TimeUnit.SECONDS);
        for (int attempt = 0; attempt < 3 && Files.exists(root); attempt++) {
            try (var files = Files.walk(root)) {
                files.sorted(java.util.Comparator.reverseOrder()).map(Path::toFile).forEach(File::delete);
            } catch (java.io.UncheckedIOException | java.io.IOException e) {
                // a file vanished during the walk: walk again
            }
        }
    }

    @Test
    void readsTheAlbumsAndReportsTheScan() {
        final List<UUID> created = List.of(
                albumList.createAlbum(List.of("2024", "first")).block(Duration.ofSeconds(30)),
                albumList.createAlbum(List.of("2024", "second")).block(Duration.ofSeconds(30)),
                albumList.createAlbum(List.of("2025", "third")).block(Duration.ofSeconds(30)));

        final List<UUID> found = albumList.listAlbums().map(AlbumList.FoundAlbum::getAlbumId).collectList()
                .block(Duration.ofSeconds(30));
        assertTrue(found.containsAll(created), found.toString());
        assertTrue(albumList.isReady());
        albumList.resetCache();
        assertTrue(albumList.isReady(), "ready also while the list is read again");

        assertNotNull(albumList.getAlbum(created.get(0)).block(Duration.ofSeconds(30)));
        assertNull(albumList.getAlbum(UUID.randomUUID()).block(Duration.ofSeconds(30)));

        assertTrue(meterRegistry.get("raoa.album-scan").timer().count() >= 1);
        assertEquals(found.size(), (int) meterRegistry.get("raoa.album-scan.albums").gauge().value());
        assertTrue(meterRegistry.get("raoa.album-scan.age").gauge().value() >= 0);
        assertEquals(0.0, meterRegistry.get("raoa.album-scan.failures").counter().count());
    }

    @Test
    void anImportCommitKeepsTheListAvailable() {
        albumList.createAlbum(List.of("2024", "first")).block(Duration.ofSeconds(30));
        albumList.listAlbums().collectList().block(Duration.ofSeconds(30));
        final long scans = meterRegistry.get("raoa.album-scan").timer().count();

        // the list is read again in the background, and answered from the old one meanwhile
        albumList.createImporter(null).commitAll().block(Duration.ofSeconds(30));
        final List<UUID> found = albumList.listAlbums().map(AlbumList.FoundAlbum::getAlbumId).collectList()
                .block(Duration.ofSeconds(30));
        assertTrue(found.size() >= 2);
        assertTrue(meterRegistry.get("raoa.album-scan").timer().count() >= scans);
    }

    @Test
    void theNamesOfTheScanMetricsAreStable() {
        final String names = meterRegistry.getMeters().stream().map(m -> m.getId().getName()).distinct().sorted()
                .collect(Collectors.joining(","));
        assertTrue(names.contains("raoa.album-scan"), names);
    }

    @Test
    void importingTheSameFileAgainKeepsItInTheTree() throws Exception {
        final UUID id = albumList.createAlbum(List.of("2024", "reimport")).block(Duration.ofSeconds(30));
        final var access = albumList.getAlbum(id).block(Duration.ofSeconds(30));
        final Path a = Files.write(root.resolve("a.tmp"), "content a".getBytes());
        final Path b = Files.write(root.resolve("b.tmp"), "content b".getBytes());
        final var context = ch.bergturbenthal.raoa.libs.service.Updater.CommitContext.builder().message("test")
                .username("test").email("test@example.com").build();

        final var first = access.createUpdater().block(Duration.ofSeconds(30));
        first.importFile(a, "a.jpg", true).block(Duration.ofSeconds(30));
        first.importFile(b, "b.jpg", true).block(Duration.ofSeconds(30));
        assertTrue(first.commit(context).block(Duration.ofSeconds(30)));

        final Path b2 = Files.write(root.resolve("b2.tmp"), "content b changed".getBytes());
        final var second = access.createUpdater().block(Duration.ofSeconds(30));
        second.importFile(a, "a.jpg", true).block(Duration.ofSeconds(30)); // identical: must stay
        second.importFile(b2, "b.jpg", true).block(Duration.ofSeconds(30)); // changed: replaces
        assertTrue(second.commit(context).block(Duration.ofSeconds(30)));

        final List<String> names = access.listFiles(org.eclipse.jgit.treewalk.filter.TreeFilter.ALL)
                .map(ch.bergturbenthal.raoa.libs.service.GitAccess.GitFileEntry::getNameString).sort().collectList()
                .block(Duration.ofSeconds(30));
        assertEquals(List.of("a.jpg", "b.jpg"), names.stream().filter(n -> n.endsWith(".jpg")).toList());
    }

    /**
     * What the commit job of the coordinator does with every uploaded file: import it, read it back from the album and
     * compute the id from the stored content; a stored file that changed after it was written is refused.
     */
    @Test
    void anImportedFileIsReadBackAndChecked() throws Exception {
        final UUID id = albumList.createAlbum(List.of("2024", "check")).block(Duration.ofSeconds(30));
        // a real photo: the import takes only files with a time of recording
        final byte[] content;
        try (var in = getClass().getResourceAsStream("/2019-06-29-08-44-24-_DSC0742.JPG")) {
            content = in.readAllBytes();
        }
        final Path upload = Files.write(root.resolve("upload.tmp"), content);
        final var importer = albumList.createImporter(ch.bergturbenthal.raoa.libs.service.Updater.CommitContext
                .builder().message("test").username("test").email("test@example.com").build());

        final var imported = importer.importFileIntoRepository(upload, "IMG_0001.JPG", id)
                .block(Duration.ofSeconds(30));
        assertNotNull(imported);
        final org.eclipse.jgit.lib.ObjectId objectId = imported.getT2();
        // the id that git gives the content (and the client computes from the file on the device)
        assertEquals(new org.eclipse.jgit.lib.ObjectInserter.Formatter().idFor(org.eclipse.jgit.lib.Constants.OBJ_BLOB,
                content), objectId);
        final var album = albumList.getAlbum(id).block(Duration.ofSeconds(30));
        assertTrue(StoredObjectCheck.matches(album.readObject(objectId).block(Duration.ofSeconds(30)), objectId));

        // a few bytes of the stored object changed, as bad memory did to a pack
        final File loose = albumDirectory(id).resolve("objects").resolve(objectId.name().substring(0, 2))
                .resolve(objectId.name().substring(2)).toFile();
        loose.setWritable(true);
        try (java.io.RandomAccessFile file = new java.io.RandomAccessFile(loose, "rw")) {
            file.seek(file.length() / 2);
            file.write(new byte[] { 1, 2, 3, 4, 5, 6, 7, 8 });
        }
        // JGit refuses it already when it opens the object (or the check, when the damage is further on)
        org.junit.jupiter.api.Assertions.assertThrows(Exception.class, () -> StoredObjectCheck.matches(
                albumList.getAlbum(id).block(Duration.ofSeconds(30)).readObject(objectId).block(Duration.ofSeconds(30)),
                objectId));
    }

    private Path albumDirectory(final UUID id) throws Exception {
        try (var paths = Files.walk(root)) {
            return paths.filter(p -> p.getFileName().toString().equals("check.git")).findFirst().orElseThrow();
        }
    }

    @Test
    void autoaddLinesAreReadTolerantly() {
        assertTrue(BareGitAccess.parseAutoaddLine("2024-05-01").isPresent());
        assertTrue(BareGitAccess.parseAutoaddLine("2024-05-01T10:15:30").isPresent());
        assertTrue(BareGitAccess.parseAutoaddLine("2024-05-01T10:15:30+02:00").isPresent());
        assertTrue(BareGitAccess.parseAutoaddLine("garbage").isEmpty());
    }

    @Test
    void anAlbumOfAnotherProcessIsFoundWithoutTheFullRescan() throws Exception {
        albumList.createAlbum(List.of("2024", "old")).block(Duration.ofSeconds(30));
        // second instance on the same directory, like the coordinator next to the viewer
        final BareAlbumList other = new BareAlbumList(
                new Properties(root.toFile(), new File(root.toFile(), "thumbnails"), new File(root.toFile(), "import")),
                new SimpleMeterRegistry(), new ExecutorAsyncService(executor, Optional.empty()));
        other.resetCache();
        final int before = other.listAlbums().collectList().block(Duration.ofSeconds(30)).size();
        other.listAlbums().collectList().block(Duration.ofSeconds(30)); // the first check: nothing changed

        final UUID created = albumList.createAlbum(List.of("2024", "new")).block(Duration.ofSeconds(30));
        Thread.sleep(BareAlbumList.DIRECTORY_CHECK_INTERVAL.toMillis() + 200);

        final List<UUID> found = other.listAlbums().map(AlbumList.FoundAlbum::getAlbumId).collectList()
                .block(Duration.ofSeconds(30));
        assertTrue(found.contains(created), found.toString());
        assertEquals(before + 1, found.size());
    }

    @Test
    void anAutoaddOfAnotherPodIsFoundWhenAFileHasNoAlbum() {
        final UUID id = albumList.createAlbum(List.of("2024", "trip")).block(Duration.ofSeconds(30));
        // second instance, like another viewer pod: it reads the autoadd index before the autoadd is set
        final BareAlbumList other = new BareAlbumList(
                new Properties(root.toFile(), new File(root.toFile(), "thumbnails"), new File(root.toFile(), "import")),
                new SimpleMeterRegistry(), new ExecutorAsyncService(executor, Optional.empty()));
        final java.time.Instant photo = java.time.Instant.parse("2024-06-01T12:00:00Z");
        assertNull(other.albumOf(photo).block(Duration.ofSeconds(30)));

        final var context = ch.bergturbenthal.raoa.libs.service.Updater.CommitContext.builder().message("autoadd")
                .username("test").email("test@example.com").build();
        assertTrue(albumList.getAlbum(id).block(Duration.ofSeconds(30))
                .updateAutoadd(List.of(java.time.Instant.parse("2024-06-01T00:00:00Z")), context)
                .block(Duration.ofSeconds(30)));

        // an index that was just read is not read again for every file without album
        assertNull(other.albumOf(photo).block(Duration.ofSeconds(30)));
        other.autoaddRefreshOnMiss = Duration.ZERO;
        assertEquals(id, other.albumOf(photo).block(Duration.ofSeconds(30)));
    }

    @Test
    void updatesAnAlbumThatAnotherProcessCommittedToMeanwhile() throws Exception {
        final UUID id = albumList.createAlbum(List.of("2026", "shared")).block(Duration.ofSeconds(30));
        final var access = albumList.getAlbum(id).block(Duration.ofSeconds(30));
        // reads (and so caches) the state of the repository, as a request of the viewer does
        assertNotNull(access.getMetadata().block(Duration.ofSeconds(30)));

        // another pod commits to the same repository: its own access, so the cache above does not see it
        final java.io.File gitDir = access.getRepository().block(Duration.ofSeconds(30)).getDirectory();
        final var other = BareGitAccess.accessOf(gitDir.toPath(), Path.of("shared"),
                new ExecutorAsyncService(executor, Optional.of(meterRegistry)),
                reactor.core.scheduler.Schedulers.immediate(), meterRegistry);
        final var context = ch.bergturbenthal.raoa.libs.service.Updater.CommitContext.builder().message("other")
                .build();
        assertTrue(other.updateMetadata(meta -> meta.toBuilder().albumTitle("from the other pod").build(), context)
                .block(Duration.ofSeconds(30)));

        // before: "Lock Failure committing .raoa.json"
        assertTrue(access.updateMetadata(meta -> meta.toBuilder().titleEntry("cover.jpg").build(), context)
                .block(Duration.ofSeconds(30)));
        Thread.sleep(300); // the metadata of an access is kept for 100 ms
        final var result = access.getMetadata().block(Duration.ofSeconds(30));
        assertEquals("cover.jpg", result.getTitleEntry());
        assertEquals("from the other pod", result.getAlbumTitle(), "the change of the other pod is not lost");
    }

    @Test
    void namesTheLeftOverLockFileWhenAnUpdateCannotLockTheRef() throws Exception {
        final UUID id = albumList.createAlbum(List.of("2026", "locked")).block(Duration.ofSeconds(30));
        final var access = albumList.getAlbum(id).block(Duration.ofSeconds(30));
        final File gitDir = access.getRepository().block(Duration.ofSeconds(30)).getDirectory();
        // what a pod that was killed in the middle of a commit leaves behind
        assertTrue(new File(gitDir, "refs/heads/master.lock").createNewFile());

        final var context = ch.bergturbenthal.raoa.libs.service.Updater.CommitContext.builder().message("x").build();
        final var error = org.junit.jupiter.api.Assertions.assertThrows(IllegalStateException.class,
                () -> access.updateMetadata(meta -> meta.toBuilder().titleEntry("cover.jpg").build(), context)
                        .block(Duration.ofSeconds(30)));
        assertTrue(error.getMessage().startsWith("Lock Failure committing .raoa.json"), error.getMessage());
        assertTrue(error.getMessage().contains("refs/heads/master.lock exists"), error.getMessage());
    }

    @Test
    void updatesMasterAlsoWhenHeadPointsToAnotherBranch() throws Exception {
        final UUID id = albumList.createAlbum(List.of("2026", "nomaster")).block(Duration.ofSeconds(30));
        final var access = albumList.getAlbum(id).block(Duration.ofSeconds(30));
        final var repository = access.getRepository().block(Duration.ofSeconds(30));
        // repositories of the old sync scripts: HEAD points to a branch that is not the one that is read
        final var link = repository.getRefDatabase().newUpdate("HEAD", false);
        assertEquals(org.eclipse.jgit.lib.RefUpdate.Result.FORCED, link.link("refs/heads/nomaster"));
        access.forgetCachedState();

        final var context = ch.bergturbenthal.raoa.libs.service.Updater.CommitContext.builder().message("x").build();
        assertTrue(access.updateMetadata(meta -> meta.toBuilder().titleEntry("cover.jpg").build(), context)
                .block(Duration.ofSeconds(30)));
        Thread.sleep(300);
        assertEquals("cover.jpg", access.getMetadata().block(Duration.ofSeconds(30)).getTitleEntry());
        assertNull(repository.getRefDatabase().exactRef("refs/heads/nomaster"), "nomaster is not touched");
    }
}

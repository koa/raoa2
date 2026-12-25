package ch.bergturbenthal.raoa.coordinator.service.impl.repack;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertTrue;

import ch.bergturbenthal.raoa.coordinator.model.CoordinatorProperties;
import io.micrometer.core.instrument.simple.SimpleMeterRegistry;
import java.io.IOException;
import java.nio.file.Path;
import java.time.Duration;
import java.time.Instant;
import java.util.Random;
import java.util.UUID;
import org.eclipse.jgit.internal.storage.file.FileRepository;
import org.eclipse.jgit.lib.CommitBuilder;
import org.eclipse.jgit.lib.Constants;
import org.eclipse.jgit.lib.FileMode;
import org.eclipse.jgit.lib.ObjectId;
import org.eclipse.jgit.lib.ObjectInserter;
import org.eclipse.jgit.lib.PersonIdent;
import org.eclipse.jgit.lib.RefUpdate;
import org.eclipse.jgit.lib.TreeFormatter;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

/** The repack right after an import, and the hold of the news about the album until it is done. */
class RepackServiceTest {
    private static final UUID ALBUM = UUID.randomUUID();

    @TempDir
    Path dir;
    private Path repository;
    private ObjectId head;
    private final Random random = new Random(2);
    private RepackService service;

    @BeforeEach
    void setUp() throws IOException {
        repository = dir.resolve("album.git");
        try (FileRepository repo = new FileRepository(repository.toFile())) {
            repo.create(true);
        }
    }

    @AfterEach
    void tearDown() {
        if (service != null)
            service.stop();
    }

    private RepackService service(final boolean enabled) {
        final CoordinatorProperties.Repack settings = new CoordinatorProperties.Repack();
        settings.setEnabled(enabled);
        settings.setSettleTime(Duration.ZERO);
        service = new RepackService(settings, dir.toFile(), new SimpleMeterRegistry(),
                album -> album.equals(ALBUM) ? repository : null, false);
        return service;
    }

    private void commit() throws IOException {
        try (FileRepository repo = new FileRepository(repository.toFile());
                ObjectInserter inserter = repo.newObjectInserter()) {
            final byte[] photo = new byte[100_000];
            random.nextBytes(photo);
            final ObjectId blob = inserter.insert(Constants.OBJ_BLOB, photo);
            final TreeFormatter tree = new TreeFormatter();
            tree.append("photo.jpg", FileMode.REGULAR_FILE, blob);
            final CommitBuilder commit = new CommitBuilder();
            commit.setTreeId(inserter.insert(tree));
            if (head != null)
                commit.setParentId(head);
            final PersonIdent ident = new PersonIdent("t", "t@example.org");
            commit.setAuthor(ident);
            commit.setCommitter(ident);
            commit.setMessage("import");
            head = inserter.insert(commit);
            inserter.flush();
            final RefUpdate update = repo.updateRef("refs/heads/master");
            update.setNewObjectId(head);
            update.setForceUpdate(true);
            update.update();
        }
    }

    private void awaitReleased() throws InterruptedException {
        final Instant end = Instant.now().plusSeconds(20);
        while (service.holdsBack(ALBUM) && Instant.now().isBefore(end))
            Thread.sleep(20);
    }

    @Test
    void packsTheImportAtOnceAndHoldsTheNewsUntilThen() throws Exception {
        final RepackService service = service(true);
        commit();
        new RepositoryRepacker(RepositoryRepacker.Settings.builder().settleTime(Duration.ZERO).build(),
                java.util.concurrent.Executors.newSingleThreadScheduledExecutor()).repack(repository, Instant.now());
        final int packsBefore = RepositoryRepacker.packNames(repository.resolve("objects").resolve("pack")).size();

        service.importStarted(ALBUM);
        assertTrue(service.holdsBack(ALBUM), "held from the start of the import");
        commit();
        assertTrue(service.holdsBack(ALBUM), "the commit alone does not release it");
        service.importFinished(ALBUM);
        awaitReleased();

        assertFalse(service.holdsBack(ALBUM));
        assertEquals(0, RepositoryRepacker.looseObjects(repository).size(), "packed before the news goes out");
        assertEquals(packsBefore + 1,
                RepositoryRepacker.packNames(repository.resolve("objects").resolve("pack")).size(),
                "one more pack, the big pack stays");
    }

    @Test
    void anAlbumWithTwoImportsIsHeldUntilBothArePacked() throws Exception {
        final RepackService service = service(true);
        service.importStarted(ALBUM);
        service.importStarted(ALBUM);
        commit();
        service.importFinished(ALBUM);
        Thread.sleep(500);
        assertTrue(service.holdsBack(ALBUM), "the second import is still running");
        commit();
        service.importFinished(ALBUM);
        awaitReleased();
        assertFalse(service.holdsBack(ALBUM));
        assertEquals(0, RepositoryRepacker.looseObjects(repository).size());
    }

    @Test
    void aFailingRepackReleasesTheAlbumAsWell() throws Exception {
        final RepackService service = service(true);
        final UUID unknown = UUID.randomUUID();
        service.importStarted(unknown);
        service.importFinished(unknown);
        final Instant end = Instant.now().plusSeconds(20);
        while (service.holdsBack(unknown) && Instant.now().isBefore(end))
            Thread.sleep(20);
        assertFalse(service.holdsBack(unknown), "news is late at worst, never lost");
    }

    @Test
    void withoutTheRepackInTheCoordinatorNothingIsHeld() {
        final RepackService service = service(false);
        service.importStarted(ALBUM);
        assertFalse(service.holdsBack(ALBUM));
        service.importFinished(ALBUM);
    }
}

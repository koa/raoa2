package ch.bergturbenthal.raoa.libs.service.impl;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import ch.bergturbenthal.raoa.libs.properties.Properties;
import ch.bergturbenthal.raoa.libs.service.GitAccess;
import ch.bergturbenthal.raoa.libs.service.Updater;
import io.micrometer.core.instrument.simple.SimpleMeterRegistry;
import java.io.File;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.time.Duration;
import java.util.Comparator;
import java.util.List;
import java.util.Optional;
import java.util.Set;
import java.util.UUID;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.TimeUnit;
import org.eclipse.jgit.api.Git;
import org.eclipse.jgit.lib.ObjectLoader;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;

class StarFilesTest {
    private static final Duration TIMEOUT = Duration.ofSeconds(30);
    private static final String A = "a".repeat(40);
    private static final String B = "b".repeat(40);
    private static final String C = "c".repeat(40);
    private static final UUID ANNA = UUID.fromString("11111111-1111-1111-1111-111111111111");
    private static final UUID BEAT = UUID.fromString("22222222-2222-2222-2222-222222222222");
    private static final Updater.CommitContext CONTEXT = Updater.CommitContext.builder().message("stars")
            .username("test").email("test@example.com").build();

    private Path root;
    private ExecutorService executor;
    private GitAccess album;
    private UUID id;

    @BeforeEach
    void setUp() throws Exception {
        root = Files.createTempDirectory("stars");
        Git.init().setDirectory(root.resolve(".meta.git").toFile()).setBare(true).call().close();
        final Properties properties = new Properties(root.toFile(), new File(root.toFile(), "thumbnails"),
                new File(root.toFile(), "import"));
        executor = Executors.newFixedThreadPool(4);
        final SimpleMeterRegistry meterRegistry = new SimpleMeterRegistry();
        final BareAlbumList albumList = new BareAlbumList(properties, meterRegistry,
                new ExecutorAsyncService(executor, Optional.of(meterRegistry)));
        id = albumList.createAlbum(List.of("2026", "stars")).block(TIMEOUT);
        album = albumList.getAlbum(id).block(TIMEOUT);
    }

    @AfterEach
    void tearDown() throws Exception {
        executor.shutdownNow();
        executor.awaitTermination(10, TimeUnit.SECONDS);
        try (var files = Files.walk(root)) {
            files.sorted(Comparator.reverseOrder()).map(Path::toFile).forEach(File::delete);
        }
    }

    private String content(final UUID user) {
        album.forgetCachedState();
        final ObjectLoader loader = album.readObject(StarFiles.filename(user)).block(TIMEOUT);
        return loader == null ? null : new String(loader.getBytes(), StandardCharsets.UTF_8);
    }

    @Test
    void theFileIsSortedWithOneIdPerLine() {
        assertEquals("[\n  \"" + A + "\",\n  \"" + B + "\"\n]\n",
                new String(StarFiles.format(List.of(B, A, B)), StandardCharsets.UTF_8));
        assertEquals("[]\n", new String(StarFiles.format(List.of()), StandardCharsets.UTF_8));
    }

    @Test
    void parsingKeepsOnlyEntryIds() {
        final String text = "[\"" + B.toUpperCase() + "\", \"" + A + "\", \"no id\", 3]";
        assertEquals(List.of(A, B), List.copyOf(StarFiles.parse(text.getBytes(StandardCharsets.UTF_8))));
        assertThrows(IllegalArgumentException.class, () -> StarFiles.parse("{}".getBytes(StandardCharsets.UTF_8)));
        assertThrows(IllegalArgumentException.class, () -> StarFiles.parse("[".getBytes(StandardCharsets.UTF_8)));
    }

    @Test
    void recognizesTheStarFiles() {
        assertTrue(StarFiles.isStarFile(StarFiles.filename(ANNA)));
        assertFalse(StarFiles.isStarFile(".stars/someone.json"));
        assertFalse(StarFiles.isStarFile(".raoa.json"));
        assertFalse(StarFiles.isStarFile("sub/" + StarFiles.filename(ANNA)));
    }

    @Test
    void eachUserHasAFileOfTheirOwn() {
        assertEquals(Set.of(), StarFiles.read(album, ANNA).block(TIMEOUT));

        assertEquals(Set.of(A, B), StarFiles.update(album, ANNA, Set.of(B, A), Set.of(), CONTEXT).block(TIMEOUT));
        assertEquals(Set.of(C), StarFiles.update(album, BEAT, Set.of(C), Set.of(), CONTEXT).block(TIMEOUT));

        assertEquals(new String(StarFiles.format(List.of(A, B)), StandardCharsets.UTF_8), content(ANNA));
        assertEquals(Set.of(A, B), StarFiles.read(album, ANNA).block(TIMEOUT));
        assertEquals(Set.of(C), StarFiles.read(album, BEAT).block(TIMEOUT));
    }

    @Test
    void removingTheLastStarDeletesTheFile() {
        StarFiles.update(album, ANNA, Set.of(A, B), Set.of(), CONTEXT).block(TIMEOUT);
        assertEquals(Set.of(B), StarFiles.update(album, ANNA, Set.of(), Set.of(A, C), CONTEXT).block(TIMEOUT));
        assertEquals(Set.of(), StarFiles.update(album, ANNA, Set.of(), Set.of(B), CONTEXT).block(TIMEOUT));
        assertNull(content(ANNA));
        // the album itself is still there and readable
        assertTrue(album.getMetadata().blockOptional(TIMEOUT).isPresent());
    }

    @Test
    void withoutAChangeNothingIsCommitted() {
        StarFiles.update(album, ANNA, Set.of(A), Set.of(), CONTEXT).block(TIMEOUT);
        final var before = album.getCurrentVersion().block(TIMEOUT);
        StarFiles.update(album, ANNA, Set.of(A), Set.of(C), CONTEXT).block(TIMEOUT);
        StarFiles.update(album, BEAT, Set.of(), Set.of(A), CONTEXT).block(TIMEOUT);
        album.forgetCachedState();
        assertEquals(before, album.getCurrentVersion().block(TIMEOUT));
    }

    @Test
    void anIdInBothListsIsAdded() {
        assertEquals(Set.of(A), StarFiles.update(album, ANNA, Set.of(A), Set.of(A), CONTEXT).block(TIMEOUT));
    }

    @Test
    void refusesWhatIsNoEntryId() {
        assertThrows(IllegalArgumentException.class,
                () -> StarFiles.update(album, ANNA, Set.of("../x"), Set.of(), CONTEXT).block(TIMEOUT));
        assertNull(content(ANNA));
    }

    @Test
    void keepsWhatAnotherProcessCommittedJustBefore() {
        // second instance on the same directory, like another viewer pod
        final BareAlbumList otherList = new BareAlbumList(
                new Properties(root.toFile(), new File(root.toFile(), "thumbnails"), new File(root.toFile(), "import")),
                new SimpleMeterRegistry(), new ExecutorAsyncService(executor, Optional.empty()));
        final GitAccess other = otherList.getAlbum(id).block(TIMEOUT);
        // both have read (and cached) the album without stars
        assertEquals(Set.of(), StarFiles.read(album, ANNA).block(TIMEOUT));
        assertEquals(Set.of(), StarFiles.read(other, ANNA).block(TIMEOUT));

        StarFiles.update(other, ANNA, Set.of(A), Set.of(), CONTEXT).block(TIMEOUT);
        assertEquals(Set.of(A, B), StarFiles.update(album, ANNA, Set.of(B), Set.of(), CONTEXT).block(TIMEOUT));
        assertEquals(Set.of(A, B), Set.copyOf(StarFiles.parse(content(ANNA).getBytes(StandardCharsets.UTF_8))));
    }
}

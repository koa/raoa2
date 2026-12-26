package ch.bergturbenthal.raoa.elastic.service.impl;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNull;

import ch.bergturbenthal.raoa.elastic.model.AlbumEntryData;
import ch.bergturbenthal.raoa.elastic.repository.AlbumDataEntryRepository;
import ch.bergturbenthal.raoa.libs.properties.Properties;
import ch.bergturbenthal.raoa.libs.service.GitAccess;
import ch.bergturbenthal.raoa.libs.service.Updater;
import ch.bergturbenthal.raoa.libs.service.impl.BareAlbumList;
import ch.bergturbenthal.raoa.libs.service.impl.ExecutorAsyncService;
import ch.bergturbenthal.raoa.libs.service.impl.StarFiles;
import io.micrometer.core.instrument.simple.SimpleMeterRegistry;
import java.io.File;
import java.lang.reflect.Proxy;
import java.nio.file.Files;
import java.nio.file.Path;
import java.time.Duration;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.List;
import java.util.Map;
import java.util.Optional;
import java.util.Set;
import java.util.UUID;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicInteger;
import org.eclipse.jgit.api.Git;
import org.eclipse.jgit.lib.ObjectId;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;
import org.reactivestreams.Publisher;
import org.springframework.data.elasticsearch.core.document.Document;
import reactor.core.publisher.Flux;
import reactor.core.publisher.Mono;

class StarIndexTest {
    private static final Duration TIMEOUT = Duration.ofSeconds(30);
    private static final ObjectId A = ObjectId.fromString("a".repeat(40));
    private static final ObjectId B = ObjectId.fromString("b".repeat(40));
    private static final ObjectId C = ObjectId.fromString("c".repeat(40));
    private static final UUID ANNA = UUID.fromString("11111111-1111-1111-1111-111111111111");
    private static final UUID BEAT = UUID.fromString("22222222-2222-2222-2222-222222222222");
    private static final Updater.CommitContext CONTEXT = Updater.CommitContext.builder().message("stars").build();

    private Path root;
    private ExecutorService executor;
    private UUID albumId;
    private GitAccess album;
    /** the index of the entries: document id → entry */
    private final Map<String, AlbumEntryData> stored = new ConcurrentHashMap<>();
    private final AtomicInteger saved = new AtomicInteger();
    private final List<Document> mappings = new ArrayList<>();
    private StarIndex starIndex;

    @BeforeEach
    void setUp() throws Exception {
        root = Files.createTempDirectory("star-index");
        Git.init().setDirectory(root.resolve(".meta.git").toFile()).setBare(true).call().close();
        executor = Executors.newFixedThreadPool(4);
        final SimpleMeterRegistry meterRegistry = new SimpleMeterRegistry();
        final BareAlbumList albumList = new BareAlbumList(
                new Properties(root.toFile(), new File(root.toFile(), "thumbnails"), new File(root.toFile(), "import")),
                meterRegistry, new ExecutorAsyncService(executor, Optional.of(meterRegistry)));
        albumId = albumList.createAlbum(List.of("2026", "stars")).block(TIMEOUT);
        album = albumList.getAlbum(albumId).block(TIMEOUT);
        for (final ObjectId id : List.of(A, B, C))
            store(AlbumEntryData.builder().albumId(albumId).entryId(id).filename(id.name() + ".jpg").build());
        saved.set(0);
        starIndex = new StarIndex(repository(), mapping -> {
            mappings.add(mapping);
            return Mono.just(true);
        });
    }

    @AfterEach
    void tearDown() throws Exception {
        executor.shutdownNow();
        executor.awaitTermination(10, TimeUnit.SECONDS);
        try (var files = Files.walk(root)) {
            files.sorted(Comparator.reverseOrder()).map(Path::toFile).forEach(File::delete);
        }
    }

    private void store(final AlbumEntryData entry) {
        stored.put(entry.getDocumentId(), entry);
    }

    private AlbumEntryData entry(final ObjectId id) {
        return stored.get(AlbumEntryData.createDocumentId(albumId, id));
    }

    /** the three methods of the repository that the index uses, in memory */
    @SuppressWarnings("unchecked")
    private AlbumDataEntryRepository repository() {
        return (AlbumDataEntryRepository) Proxy.newProxyInstance(getClass().getClassLoader(),
                new Class<?>[] { AlbumDataEntryRepository.class }, (proxy, method, args) -> switch (method.getName()) {
                    case "findByAlbumId" ->
                            Flux.fromIterable(List.copyOf(stored.values())).filter(e -> e.getAlbumId().equals(args[0]));
                    case "findById" -> Mono.justOrEmpty(stored.get((String) args[0]));
                    case "saveAll" -> Flux.from((Publisher<AlbumEntryData>) args[0]).doOnNext(e -> {
                        saved.incrementAndGet();
                        store(e);
                    });
                    default -> throw new UnsupportedOperationException(method.getName());
                });
    }

    @Test
    void readsWhoStarredWhat() {
        StarFiles.update(album, ANNA, Set.of(A.name(), B.name()), Set.of(), CONTEXT).block(TIMEOUT);
        StarFiles.update(album, BEAT, Set.of(B.name()), Set.of(), CONTEXT).block(TIMEOUT);

        assertEquals(Map.of(A, Set.of(ANNA), B, Set.of(ANNA, BEAT)), StarIndex.readStars(album).block(TIMEOUT));
    }

    @Test
    void theAlbumIsBroughtInStepWithItsFiles() {
        // C has a star in the index that is no longer in the files, A and B have none yet
        store(entry(C).toBuilder().starredBy(Set.of(BEAT)).build());
        StarFiles.update(album, ANNA, Set.of(A.name(), B.name()), Set.of(), CONTEXT).block(TIMEOUT);
        StarFiles.update(album, BEAT, Set.of(B.name()), Set.of(), CONTEXT).block(TIMEOUT);

        assertEquals(3L, starIndex.syncAlbum(albumId, album).block(TIMEOUT));
        assertEquals(Set.of(ANNA), entry(A).getStarredBy());
        assertEquals(Set.of(ANNA, BEAT), entry(B).getStarredBy());
        assertNull(entry(C).getStarredBy());
        assertEquals(1, mappings.size());
        assertEquals("{\"properties\":{\"starredBy\":{\"type\":\"keyword\"}}}", mappings.get(0).toJson());

        // nothing changed: nothing is written, the mapping is not sent again
        saved.set(0);
        assertEquals(0L, starIndex.syncAlbum(albumId, album).block(TIMEOUT));
        assertEquals(0, saved.get());
        assertEquals(1, mappings.size());
    }

    /**
     * The coordinator keeps the tree of an album for 20 s and the version on its own: it may see the new version of a
     * star that the viewer (another process) committed and wrote to the index, and still read the old star file. The
     * sync then took the star away again and the poller marked the version as done (seen: of three stars set a few
     * seconds apart only the first was left).
     */
    @Test
    void aStarThatAnotherProcessCommittedMeanwhileIsKept() {
        StarFiles.update(album, ANNA, Set.of(A.name()), Set.of(), CONTEXT).block(TIMEOUT);
        // the coordinator reads the album: its tree is cached from now on
        assertEquals(1L, starIndex.syncAlbum(albumId, album).block(TIMEOUT));

        // the viewer of another pod: the commit, then its write to the index
        final SimpleMeterRegistry meterRegistry = new SimpleMeterRegistry();
        final GitAccess viewer = new BareAlbumList(
                new Properties(root.toFile(), new File(root.toFile(), "thumbnails"), new File(root.toFile(), "import")),
                meterRegistry, new ExecutorAsyncService(executor, Optional.of(meterRegistry))).getAlbum(albumId)
                        .block(TIMEOUT);
        final Set<String> stars = StarFiles.update(viewer, ANNA, Set.of(B.name()), Set.of(), CONTEXT).block(TIMEOUT);
        starIndex.updateUser(albumId, ANNA, stars, Set.of(B.name())).block(TIMEOUT);

        assertEquals(0L, starIndex.syncAlbum(albumId, album).block(TIMEOUT));
        assertEquals(Set.of(ANNA), entry(A).getStarredBy());
        assertEquals(Set.of(ANNA), entry(B).getStarredBy());
    }

    @Test
    void theStarsOfOneUserAreWrittenAtOnce() {
        store(entry(B).toBuilder().starredBy(Set.of(BEAT)).build());

        assertEquals(2L, starIndex.updateUser(albumId, ANNA, Set.of(A.name(), B.name()), Set.of(A.name(), B.name()))
                .block(TIMEOUT));
        assertEquals(Set.of(ANNA), entry(A).getStarredBy());
        assertEquals(Set.of(ANNA, BEAT), entry(B).getStarredBy());

        // only the named entries are touched; the stars of others stay
        assertEquals(1L,
                starIndex.updateUser(albumId, ANNA, Set.of(A.name()), Set.of(B.name(), C.name())).block(TIMEOUT));
        assertEquals(Set.of(ANNA), entry(A).getStarredBy());
        assertEquals(Set.of(BEAT), entry(B).getStarredBy());
        assertNull(entry(C).getStarredBy());
    }

    @Test
    void aFailedMappingIsTriedAgain() {
        final AtomicInteger calls = new AtomicInteger();
        final StarIndex failing = new StarIndex(repository(),
                mapping -> calls.incrementAndGet() == 1 ? Mono.error(new IllegalStateException("down"))
                        : Mono.just(true));
        org.junit.jupiter.api.Assertions.assertThrows(IllegalStateException.class,
                () -> failing.ensureMapping().block(TIMEOUT));
        failing.ensureMapping().block(TIMEOUT);
        failing.ensureMapping().block(TIMEOUT);
        assertEquals(2, calls.get());
    }
}

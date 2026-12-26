package ch.bergturbenthal.raoa.viewer.interfaces.graphql;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.mockito.ArgumentMatchers.any;
import static org.mockito.ArgumentMatchers.eq;
import static org.mockito.Mockito.mock;
import static org.mockito.Mockito.never;
import static org.mockito.Mockito.verify;
import static org.mockito.Mockito.when;

import ch.bergturbenthal.raoa.elastic.model.PersonalUserData;
import ch.bergturbenthal.raoa.elastic.model.User;
import ch.bergturbenthal.raoa.elastic.service.DataViewService;
import ch.bergturbenthal.raoa.elastic.service.impl.StarIndex;
import ch.bergturbenthal.raoa.libs.properties.Properties;
import ch.bergturbenthal.raoa.libs.service.GitAccess;
import ch.bergturbenthal.raoa.libs.service.Updater;
import ch.bergturbenthal.raoa.libs.service.impl.BareAlbumList;
import ch.bergturbenthal.raoa.libs.service.impl.ExecutorAsyncService;
import ch.bergturbenthal.raoa.libs.service.impl.StarFiles;
import ch.bergturbenthal.raoa.viewer.model.graphql.QueryContext;
import ch.bergturbenthal.raoa.viewer.service.AuthorizationManager;
import io.micrometer.core.instrument.simple.SimpleMeterRegistry;
import java.io.File;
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
import org.eclipse.jgit.lib.Constants;
import org.eclipse.jgit.lib.ObjectInserter;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;
import org.springframework.security.core.context.SecurityContext;
import reactor.core.publisher.Mono;

/** Stars of a person in an album: only editors of the album set them, and only on its photos and videos. */
class StarsMutationTest {
    private static final Duration TIMEOUT = Duration.ofSeconds(30);
    private Path root;
    private ExecutorService executor;
    private UUID albumId;
    private GitAccess album;
    private String photo;
    private String sidecar;
    private QueryContext queryContext;
    private AuthorizationManager authorizationManager;
    private StarIndex starIndex;
    private Mutation mutation;

    @BeforeEach
    void setUp() throws Exception {
        root = Files.createTempDirectory("stars");
        Git.init().setDirectory(root.resolve(".meta.git").toFile()).setBare(true).call().close();
        executor = Executors.newFixedThreadPool(4);
        final SimpleMeterRegistry meterRegistry = new SimpleMeterRegistry();
        final BareAlbumList albumList = new BareAlbumList(
                new Properties(root.toFile(), new File(root.toFile(), "thumbnails"), new File(root.toFile(), "import")),
                meterRegistry, new ExecutorAsyncService(executor, Optional.of(meterRegistry)));
        albumId = albumList.createAlbum(List.of("2026", "stars")).block(TIMEOUT);
        album = albumList.getAlbum(albumId).block(TIMEOUT);
        photo = importFile("a.jpg", "photo");
        sidecar = importFile("a.jpg.xmp", "xmp");

        authorizationManager = mock(AuthorizationManager.class);
        queryContext = mock(QueryContext.class);
        final QueryContextSupplier supplier = mock(QueryContextSupplier.class);
        when(supplier.createContext()).thenAnswer(inv -> Mono.just(queryContext));
        final DataViewService dataViewService = mock(DataViewService.class);
        starIndex = mock(StarIndex.class);
        when(starIndex.updateUser(any(), any(), any(), any())).thenReturn(Mono.just(1L));
        mutation = new Mutation(null, authorizationManager, supplier, dataViewService, albumList, null, null, List.of(),
                starIndex);
    }

    @AfterEach
    void tearDown() throws Exception {
        executor.shutdownNow();
        executor.awaitTermination(10, TimeUnit.SECONDS);
        try (var files = Files.walk(root)) {
            files.sorted(Comparator.reverseOrder()).map(Path::toFile).forEach(File::delete);
        }
    }

    private String importFile(final String name, final String content) throws Exception {
        final Path file = Files.writeString(root.resolve(name + ".tmp"), content);
        final Updater updater = album.createUpdater().block(TIMEOUT);
        updater.importFile(file, name).block(TIMEOUT);
        updater.commit(Updater.CommitContext.builder().message("import").build()).block(TIMEOUT);
        return new ObjectInserter.Formatter().idFor(Constants.OBJ_BLOB, content.getBytes()).name();
    }

    private User signedIn(final boolean mayModifyAlbum) {
        final User user = User.builder().id(UUID.randomUUID()).editor(true).visibleAlbums(Set.of(albumId))
                .userData(PersonalUserData.builder().name("Eva").email("eva@example.com").build()).build();
        when(queryContext.getCurrentUser()).thenReturn(Optional.of(user));
        when(authorizationManager.canUserModifyAlbum(org.mockito.ArgumentMatchers.<SecurityContext> any(), eq(albumId)))
                .thenReturn(Mono.just(mayModifyAlbum));
        return user;
    }

    @Test
    void anEditorOfTheAlbumStarsAPhoto() {
        final User eva = signedIn(true);

        assertEquals(List.of(photo),
                mutation.setStars(albumId, List.of(photo.toUpperCase()), List.of()).block(TIMEOUT));
        assertEquals(Set.of(photo), StarFiles.read(album, eva.getId()).block(TIMEOUT));

        assertEquals(List.of(), mutation.setStars(albumId, List.of(), List.of(photo)).block(TIMEOUT));
        assertEquals(Set.of(), StarFiles.read(album, eva.getId()).block(TIMEOUT));

        // the index is told right away, with the stars afterwards and the ids that were named
        verify(starIndex).updateUser(albumId, eva.getId(), Set.of(photo), Set.of(photo));
        verify(starIndex).updateUser(albumId, eva.getId(), Set.of(), Set.of(photo));
    }

    @Test
    void whoMayNotChangeTheAlbumGetsNull() {
        final User eva = signedIn(false);

        assertNull(mutation.setStars(albumId, List.of(photo), List.of()).block(TIMEOUT));
        assertEquals(Set.of(), StarFiles.read(album, eva.getId()).block(TIMEOUT));
        verify(starIndex, never()).updateUser(any(), any(), any(), any());
    }

    @Test
    void withoutLoginNothingHappens() {
        when(queryContext.getCurrentUser()).thenReturn(Optional.empty());
        when(authorizationManager.canUserModifyAlbum(org.mockito.ArgumentMatchers.<SecurityContext> any(), eq(albumId)))
                .thenReturn(Mono.just(true));

        assertNull(mutation.setStars(albumId, List.of(photo), List.of()).block(TIMEOUT));
    }

    @Test
    void onlyPhotosAndVideosOfTheAlbumGetAStar() {
        final User eva = signedIn(true);

        assertThrows(IllegalArgumentException.class,
                () -> mutation.setStars(albumId, List.of(sidecar), List.of()).block(TIMEOUT));
        assertThrows(IllegalArgumentException.class,
                () -> mutation.setStars(albumId, List.of("f".repeat(40)), List.of()).block(TIMEOUT));
        assertEquals(Set.of(), StarFiles.read(album, eva.getId()).block(TIMEOUT));

        // a photo that is gone may still lose its star
        mutation.setStars(albumId, List.of(photo), List.of()).block(TIMEOUT);
        assertEquals(List.of(photo), mutation.setStars(albumId, List.of(), List.of("f".repeat(40))).block(TIMEOUT));
    }
}

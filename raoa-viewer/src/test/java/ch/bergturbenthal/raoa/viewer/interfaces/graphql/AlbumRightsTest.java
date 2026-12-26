package ch.bergturbenthal.raoa.viewer.interfaces.graphql;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.mockito.ArgumentMatchers.any;
import static org.mockito.ArgumentMatchers.eq;
import static org.mockito.Mockito.mock;
import static org.mockito.Mockito.never;
import static org.mockito.Mockito.verify;
import static org.mockito.Mockito.when;

import ch.bergturbenthal.raoa.elastic.model.PersonalUserData;
import ch.bergturbenthal.raoa.elastic.model.User;
import ch.bergturbenthal.raoa.elastic.service.DataViewService;
import ch.bergturbenthal.raoa.elastic.service.UserManager;
import ch.bergturbenthal.raoa.libs.service.AlbumList;
import ch.bergturbenthal.raoa.viewer.interfaces.graphql.model.AlbumUpdate;
import ch.bergturbenthal.raoa.viewer.model.graphql.QueryContext;
import ch.bergturbenthal.raoa.viewer.service.AuthorizationManager;
import java.time.Duration;
import java.util.List;
import java.util.Optional;
import java.util.Set;
import java.util.UUID;
import java.util.concurrent.atomic.AtomicReference;
import java.util.function.Function;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;
import reactor.core.publisher.Mono;

/** Editors look after the albums, the managers of the users after who sees them. */
class AlbumRightsTest {
    private final UUID albumId = UUID.randomUUID();
    private UserManager userManager;
    private AuthorizationManager authorizationManager;
    private AlbumList albumList;
    private DataViewService dataViewService;
    private QueryContext queryContext;
    private Mutation mutation;

    @BeforeEach
    void setUp() {
        userManager = mock(UserManager.class);
        authorizationManager = mock(AuthorizationManager.class);
        albumList = mock(AlbumList.class);
        dataViewService = mock(DataViewService.class);
        queryContext = mock(QueryContext.class);
        final QueryContextSupplier supplier = mock(QueryContextSupplier.class);
        when(supplier.createContext()).thenAnswer(inv -> Mono.just(queryContext));
        when(dataViewService.readAlbum(any())).thenReturn(Mono.empty());
        when(dataViewService.updateUserData()).thenReturn(Mono.empty());
        mutation = new Mutation(userManager, authorizationManager, supplier, dataViewService, albumList, null, null,
                List.of(), null);
    }

    private User editor(final Set<UUID> visible) {
        return User.builder().id(UUID.randomUUID()).editor(true).visibleAlbums(visible)
                .userData(PersonalUserData.builder().name("Eva").build()).build();
    }

    private void signedIn(final User user, final boolean mayModifyAlbum) {
        when(queryContext.getCurrentUser()).thenReturn(Optional.of(user));
        when(queryContext.canUserEditData()).thenReturn(user.isEditor() || user.isSuperuser());
        when(queryContext.canUserManageUsers()).thenReturn(user.isSuperuser());
        when(authorizationManager.canUserModifyAlbum(
                org.mockito.ArgumentMatchers.<org.springframework.security.core.context.SecurityContext> any(),
                eq(albumId))).thenReturn(Mono.just(mayModifyAlbum));
    }

    @Test
    void anEditorWithoutAccessCannotChangeTheAlbum() {
        signedIn(editor(Set.of()), false);
        final AlbumUpdate update = new AlbumUpdate("anders", null, List.of(), List.of(), null);

        assertNull(mutation.updateAlbum(albumId, update).block(Duration.ofSeconds(5)));
        assertFalse(mutation.refreshAlbumResults(albumId).block(Duration.ofSeconds(5)));
        verify(albumList, never()).getAlbum(any());
    }

    @Test
    void anEditorWithAccessMayChangeTheAlbum() {
        signedIn(editor(Set.of(albumId)), true);
        when(albumList.getAlbum(albumId)).thenReturn(Mono.empty());

        mutation.refreshAlbumResults(albumId).block(Duration.ofSeconds(5));

        verify(albumList).getAlbum(albumId);
    }

    @Test
    void theCreatorGetsTheNewAlbum() {
        final User eva = editor(Set.of());
        signedIn(eva, true);
        when(albumList.createAlbum(any())).thenReturn(Mono.just(albumId));
        final AtomicReference<User> stored = new AtomicReference<>();
        when(userManager.context(eq(eva.getId()), any(), any())).thenAnswer(inv -> {
            @SuppressWarnings("unchecked")
            final Function<User, User> change = inv.getArgument(1);
            stored.set(change.apply(eva));
            return Mono.just(stored.get());
        });

        assertNotNull(mutation.createAlbum(List.of("2026", "Neu"), null).block(Duration.ofSeconds(5)));

        assertEquals(Set.of(albumId), stored.get().getVisibleAlbums());
        verify(dataViewService).updateUserData();
    }

    @Test
    void whoReadsEverythingGetsNothingAdded() {
        final User admin = User.builder().id(UUID.randomUUID()).superuser(true).build();
        signedIn(admin, true);
        when(albumList.createAlbum(any())).thenReturn(Mono.just(albumId));

        assertNotNull(mutation.createAlbum(List.of("2026", "Neu"), null).block(Duration.ofSeconds(5)));

        verify(userManager, never()).context(any(), any(), any());
    }

    @Test
    void aViewerCannotCreateAlbums() {
        signedIn(User.builder().id(UUID.randomUUID()).visibleAlbums(Set.of()).build(), false);

        assertNull(mutation.createAlbum(List.of("2026", "Neu"), null).block(Duration.ofSeconds(5)));

        verify(albumList, never()).createAlbum(any());
    }
}

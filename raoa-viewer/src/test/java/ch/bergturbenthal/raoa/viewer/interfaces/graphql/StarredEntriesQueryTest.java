package ch.bergturbenthal.raoa.viewer.interfaces.graphql;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.mockito.ArgumentMatchers.any;
import static org.mockito.ArgumentMatchers.eq;
import static org.mockito.Mockito.mock;
import static org.mockito.Mockito.when;

import ch.bergturbenthal.raoa.elastic.model.AlbumEntryData;
import ch.bergturbenthal.raoa.elastic.model.User;
import ch.bergturbenthal.raoa.elastic.service.DataViewService;
import ch.bergturbenthal.raoa.viewer.model.graphql.AlbumEntry;
import ch.bergturbenthal.raoa.viewer.model.graphql.QueryContext;
import ch.bergturbenthal.raoa.viewer.service.AuthorizationManager;
import java.time.Duration;
import java.time.Instant;
import java.time.OffsetDateTime;
import java.time.ZoneOffset;
import java.util.List;
import java.util.Optional;
import java.util.Set;
import java.util.UUID;
import org.eclipse.jgit.lib.ObjectId;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;
import org.mockito.ArgumentMatchers;
import org.springframework.security.core.context.SecurityContext;
import reactor.core.publisher.Flux;
import reactor.core.publisher.Mono;

/** The stars of the signed-in person over all albums: only albums they can see, sorted and limited by time. */
class StarredEntriesQueryTest {
    private static final Duration TIMEOUT = Duration.ofSeconds(10);
    private final UUID visible = UUID.randomUUID();
    private final UUID hidden = UUID.randomUUID();
    private final UUID other = UUID.randomUUID();
    private final User eva = User.builder().id(UUID.randomUUID()).build();
    private QueryContext queryContext;
    private DataViewService dataViewService;
    private Query query;

    @BeforeEach
    void setUp() {
        queryContext = mock(QueryContext.class);
        final QueryContextSupplier supplier = mock(QueryContextSupplier.class);
        when(supplier.createContext()).thenAnswer(inv -> Mono.just(queryContext));
        final AuthorizationManager authorizationManager = mock(AuthorizationManager.class);
        for (final UUID album : List.of(visible, hidden, other)) {
            when(authorizationManager.canUserAccessToAlbum(ArgumentMatchers.<SecurityContext> any(), eq(album)))
                    .thenReturn(Mono.just(album != hidden));
        }
        dataViewService = mock(DataViewService.class);
        when(dataViewService.readAlbum(any())).thenReturn(Mono.empty());
        query = new Query(supplier, dataViewService, authorizationManager, null, null, null);
    }

    private static AlbumEntryData entry(final UUID album, final int number, final Instant time) {
        return AlbumEntryData.builder().albumId(album).entryId(ObjectId.fromString("%040x".formatted(number)))
                .filename(number + ".jpg").createTime(time).starredBy(Set.of()).build();
    }

    private static Instant at(final String time) {
        return Instant.parse(time);
    }

    private List<String> ids(final OffsetDateTime from, final OffsetDateTime until) {
        return query.starredEntries(from, until).map(AlbumEntry::getId).map(id -> id.substring(38)).collectList()
                .block(TIMEOUT);
    }

    @Test
    void onlyAlbumsThePersonSeesSortedByTime() {
        when(queryContext.getCurrentUser()).thenReturn(Optional.of(eva));
        when(dataViewService.listStarredEntries(eva.getId()))
                .thenReturn(Flux.just(entry(visible, 1, at("2024-05-02T10:00:00Z")),
                        entry(hidden, 2, at("2024-05-01T10:00:00Z")), entry(other, 3, at("2024-04-01T10:00:00Z")),
                        entry(visible, 4, null), entry(visible, 5, at("2023-12-31T22:59:59Z"))));

        assertEquals(List.of("05", "03", "01", "04"), ids(null, null));
    }

    @Test
    void theTimeLimitsTheAnswer() {
        when(queryContext.getCurrentUser()).thenReturn(Optional.of(eva));
        when(dataViewService.listStarredEntries(eva.getId()))
                .thenReturn(Flux.just(entry(visible, 1, at("2023-12-31T22:59:59Z")),
                        entry(visible, 2, at("2023-12-31T23:00:00Z")), entry(visible, 3, at("2024-12-31T22:59:59Z")),
                        entry(visible, 4, at("2024-12-31T23:00:00Z")), entry(visible, 5, null)));
        final ZoneOffset zurich = ZoneOffset.ofHours(1);

        assertEquals(List.of("02", "03"), ids(OffsetDateTime.of(2024, 1, 1, 0, 0, 0, 0, zurich),
                OffsetDateTime.of(2025, 1, 1, 0, 0, 0, 0, zurich)));
    }

    @Test
    void nobodySignedInHasNoStars() {
        when(queryContext.getCurrentUser()).thenReturn(Optional.empty());

        assertEquals(List.of(), ids(null, null));
    }
}

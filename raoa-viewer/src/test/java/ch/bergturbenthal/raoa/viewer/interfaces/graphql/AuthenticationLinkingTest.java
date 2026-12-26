package ch.bergturbenthal.raoa.viewer.interfaces.graphql;

import ch.bergturbenthal.raoa.elastic.model.AuthenticationId;
import ch.bergturbenthal.raoa.elastic.model.PersonalUserData;
import ch.bergturbenthal.raoa.elastic.model.RequestAccess;
import ch.bergturbenthal.raoa.elastic.model.User;
import ch.bergturbenthal.raoa.elastic.service.DataViewService;
import ch.bergturbenthal.raoa.elastic.service.UserManager;
import ch.bergturbenthal.raoa.viewer.interfaces.graphql.model.AuthenticationChangeResult;
import ch.bergturbenthal.raoa.viewer.interfaces.graphql.model.AuthenticationChangeResult.AuthenticationChangeError;
import ch.bergturbenthal.raoa.viewer.model.graphql.QueryContext;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;
import reactor.core.publisher.Flux;
import reactor.core.publisher.Mono;

import java.time.Duration;
import java.util.List;
import java.util.Set;
import java.util.UUID;
import java.util.function.Function;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.mockito.ArgumentMatchers.any;
import static org.mockito.ArgumentMatchers.eq;
import static org.mockito.Mockito.mock;
import static org.mockito.Mockito.never;
import static org.mockito.Mockito.verify;
import static org.mockito.Mockito.when;

class AuthenticationLinkingTest {
    private static final AuthenticationId GOOGLE = AuthenticationId.builder().authority("accounts.google.com")
            .id("1234").build();
    private static final AuthenticationId POCKET = AuthenticationId.builder().authority("login.example.org").id("abcd")
            .build();
    private final UUID userId = UUID.randomUUID();
    private UserManager userManager;
    private DataViewService dataViewService;
    private QueryContext queryContext;
    private Mutation mutation;
    private User existing;

    @BeforeEach
    void setUp() {
        userManager = mock(UserManager.class);
        dataViewService = mock(DataViewService.class);
        queryContext = mock(QueryContext.class);
        when(queryContext.canUserManageUsers()).thenReturn(true);
        final QueryContextSupplier supplier = mock(QueryContextSupplier.class);
        when(supplier.createContext()).thenAnswer(inv -> Mono.just(queryContext));
        mutation = new Mutation(userManager, null, supplier, dataViewService, null, null, null, List.of(), null);
        existing = User.builder().id(userId).userData(PersonalUserData.builder().name("Hans").build())
                .authentications(Set.of(GOOGLE)).build();
        when(userManager.loadUser(userId)).thenReturn(Mono.just(existing));
        when(userManager.context(eq(userId), any(), any())).thenAnswer(inv -> {
            @SuppressWarnings("unchecked")
            final Function<User, User> change = inv.getArgument(1);
            return Mono.just(change.apply(existing));
        });
        when(dataViewService.removePendingAccessRequest(any())).thenReturn(Mono.empty());
        when(dataViewService.updateUserData()).thenReturn(Mono.empty());
    }

    private AuthenticationChangeResult assign() {
        return mutation.assignRequestToUser(POCKET, userId).block(Duration.ofSeconds(5));
    }

    private void pendingRequest() {
        when(dataViewService.getPendingRequest(POCKET)).thenReturn(Mono.just(RequestAccess.builder()
                .authenticationId(POCKET).userData(PersonalUserData.builder().name("Hans").build()).build()));
        when(dataViewService.findUserForAuthentication(POCKET)).thenReturn(Flux.empty());
    }

    @Test
    void linksTheLoginOfARequestToTheUser() {
        pendingRequest();
        final AuthenticationChangeResult result = assign();
        assertNull(result.getError());
        assertEquals(userId, result.getUser().getId());
        verify(dataViewService).removePendingAccessRequest(POCKET);
        verify(dataViewService).updateUserData();
    }

    @Test
    void theNewLoginIsAddedToTheOldOne() {
        assertEquals(Set.of(GOOGLE, POCKET), Mutation.withAuthentication(Set.of(GOOGLE), POCKET));
        assertEquals(Set.of(POCKET), Mutation.withAuthentication(null, POCKET));
        assertEquals(Set.of(GOOGLE), Mutation.withoutAuthentication(Set.of(GOOGLE, POCKET), POCKET));
    }

    @Test
    void onlyAnAdminMayLink() {
        pendingRequest();
        when(queryContext.canUserManageUsers()).thenReturn(false);
        assertEquals(AuthenticationChangeError.NOT_ALLOWED, assign().getError());
        verify(userManager, never()).context(any(), any(), any());
    }

    @Test
    void needsAPendingRequest() {
        when(dataViewService.getPendingRequest(POCKET)).thenReturn(Mono.empty());
        assertEquals(AuthenticationChangeError.REQUEST_NOT_FOUND, assign().getError());
    }

    @Test
    void aLoginOfAnotherUserIsNotTaken() {
        pendingRequest();
        when(dataViewService.findUserForAuthentication(POCKET)).thenReturn(Flux.just(existing));
        assertEquals(AuthenticationChangeError.ALREADY_ASSIGNED, assign().getError());
        verify(userManager, never()).context(any(), any(), any());
    }

    @Test
    void theUserMustExist() {
        pendingRequest();
        when(userManager.loadUser(userId)).thenReturn(Mono.empty());
        assertEquals(AuthenticationChangeError.USER_NOT_FOUND, assign().getError());
        verify(dataViewService, never()).removePendingAccessRequest(any());
    }

    @Test
    void removesAnAdditionalLogin() {
        existing = existing.toBuilder().authentications(Set.of(GOOGLE, POCKET)).build();
        when(userManager.loadUser(userId)).thenReturn(Mono.just(existing));
        final AuthenticationChangeResult result = mutation.removeAuthentication(userId, POCKET)
                .block(Duration.ofSeconds(5));
        assertNull(result.getError());
        verify(dataViewService).updateUserData();
    }

    @Test
    void theLastLoginStays() {
        assertEquals(AuthenticationChangeError.LAST_AUTHENTICATION,
                mutation.removeAuthentication(userId, GOOGLE).block(Duration.ofSeconds(5)).getError());
        verify(userManager, never()).context(any(), any(), any());
    }

    @Test
    void aForeignLoginCannotBeRemoved() {
        assertEquals(AuthenticationChangeError.NOT_ASSIGNED,
                mutation.removeAuthentication(userId, POCKET).block(Duration.ofSeconds(5)).getError());
    }
}

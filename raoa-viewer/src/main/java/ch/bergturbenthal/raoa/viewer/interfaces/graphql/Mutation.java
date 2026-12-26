package ch.bergturbenthal.raoa.viewer.interfaces.graphql;

import ch.bergturbenthal.raoa.elastic.model.AuthenticationId;
import ch.bergturbenthal.raoa.elastic.model.CommitJob;
import ch.bergturbenthal.raoa.elastic.model.GroupMembership;
import ch.bergturbenthal.raoa.elastic.model.PersonalUserData;
import ch.bergturbenthal.raoa.elastic.model.RequestAccess;
import ch.bergturbenthal.raoa.elastic.model.User;
import ch.bergturbenthal.raoa.elastic.repository.CommitJobRepository;
import ch.bergturbenthal.raoa.elastic.service.DataViewService;
import ch.bergturbenthal.raoa.elastic.service.UserManager;
import ch.bergturbenthal.raoa.elastic.service.impl.ElasticSearchDataViewService;
import ch.bergturbenthal.raoa.elastic.service.impl.StarIndex;
import ch.bergturbenthal.raoa.libs.model.AlbumMeta;
import ch.bergturbenthal.raoa.libs.service.AlbumList;
import ch.bergturbenthal.raoa.libs.service.AlbumResultsSource;
import ch.bergturbenthal.raoa.libs.service.FileImporter;
import ch.bergturbenthal.raoa.libs.service.Updater;
import ch.bergturbenthal.raoa.libs.service.UploadFilenameService;
import ch.bergturbenthal.raoa.libs.service.impl.StarFiles;
import ch.bergturbenthal.raoa.libs.service.impl.XmpWrapper;
import ch.bergturbenthal.raoa.viewer.interfaces.graphql.model.AddKeywordMutation;
import ch.bergturbenthal.raoa.viewer.interfaces.graphql.model.AlbumEntryUpdate;
import ch.bergturbenthal.raoa.viewer.interfaces.graphql.model.AlbumUpdate;
import ch.bergturbenthal.raoa.viewer.interfaces.graphql.model.AuthenticationChangeResult;
import ch.bergturbenthal.raoa.viewer.interfaces.graphql.model.AuthenticationChangeResult.AuthenticationChangeError;
import ch.bergturbenthal.raoa.viewer.interfaces.graphql.model.CommitData;
import ch.bergturbenthal.raoa.viewer.interfaces.graphql.model.CredentialUpgrade;
import ch.bergturbenthal.raoa.viewer.interfaces.graphql.model.GroupUpdate;
import ch.bergturbenthal.raoa.viewer.interfaces.graphql.model.ImportFile;
import ch.bergturbenthal.raoa.viewer.interfaces.graphql.model.ImportedFile;
import ch.bergturbenthal.raoa.viewer.interfaces.graphql.model.MutationData;
import ch.bergturbenthal.raoa.viewer.interfaces.graphql.model.MutationError;
import ch.bergturbenthal.raoa.viewer.interfaces.graphql.model.MutationResult;
import ch.bergturbenthal.raoa.viewer.interfaces.graphql.model.RemoveKeywordMutation;
import ch.bergturbenthal.raoa.viewer.interfaces.graphql.model.SingleGroupMembershipUpdate;
import ch.bergturbenthal.raoa.viewer.interfaces.graphql.model.SingleGroupUpdate;
import ch.bergturbenthal.raoa.viewer.interfaces.graphql.model.SingleUserUpdate;
import ch.bergturbenthal.raoa.viewer.interfaces.graphql.model.UpdateResult;
import ch.bergturbenthal.raoa.viewer.interfaces.graphql.model.UserUpdate;
import ch.bergturbenthal.raoa.viewer.interfaces.graphql.model.UserVisibilityUpdate;
import ch.bergturbenthal.raoa.viewer.model.graphql.Album;
import ch.bergturbenthal.raoa.viewer.model.graphql.AlbumEntry;
import ch.bergturbenthal.raoa.viewer.model.graphql.AuthenticationState;
import ch.bergturbenthal.raoa.viewer.model.graphql.CreatedTemporaryPassword;
import ch.bergturbenthal.raoa.viewer.model.graphql.GroupReference;
import ch.bergturbenthal.raoa.viewer.model.graphql.QueryContext;
import ch.bergturbenthal.raoa.viewer.model.graphql.RequestAccessResult;
import ch.bergturbenthal.raoa.viewer.model.graphql.RequestAccessResultCode;
import ch.bergturbenthal.raoa.viewer.model.graphql.UserReference;
import ch.bergturbenthal.raoa.viewer.service.AuthorizationManager;
import com.adobe.internal.xmp.XMPMeta;
import com.adobe.internal.xmp.XMPMetaFactory;
import java.io.File;
import java.time.Duration;
import java.time.Instant;
import java.time.OffsetDateTime;
import java.util.ArrayList;
import java.util.Collection;
import java.util.Collections;
import java.util.Comparator;
import java.util.HashMap;
import java.util.HashSet;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Objects;
import java.util.Optional;
import java.security.SecureRandom;
import java.util.Set;
import java.util.SortedSet;
import java.util.UUID;
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.function.BiConsumer;
import java.util.function.BiFunction;
import java.util.function.Function;
import java.util.stream.Collectors;
import java.util.stream.Stream;
import lombok.Builder;
import lombok.NonNull;
import lombok.Value;
import lombok.extern.slf4j.Slf4j;
import org.eclipse.jgit.lib.ObjectId;
import org.jetbrains.annotations.NotNull;
import org.springframework.graphql.data.method.annotation.Argument;
import org.springframework.graphql.data.method.annotation.MutationMapping;
import org.springframework.security.core.context.SecurityContext;
import org.springframework.stereotype.Controller;
import reactor.core.publisher.Flux;
import reactor.core.publisher.Mono;
import reactor.function.TupleUtils;
import reactor.util.function.Tuple2;
import reactor.util.function.Tuples;

@Slf4j
@Controller
public class Mutation {
    private static final BiConsumer<AtomicBoolean, Boolean> BOOLEAN_ACCUMULATOR = (b, v) -> {
        if (v)
            b.set(true);
    };
    private static final BiConsumer<AtomicBoolean, AtomicBoolean> BOOLEAN_COMBINER = (b1, b2) -> {
        if (b2.get())
            b1.set(true);
    };
    public static final Duration SUPERUSER_MAX_DURATION = Duration.ofDays(400);
    public static final Duration USER_MAX_DURATION = Duration.ofHours(2);
    private final UserManager userManager;
    private final AuthorizationManager authorizationManager;
    private final QueryContextSupplier queryContextSupplier;
    private final DataViewService dataViewService;
    private final AlbumList albumList;
    private final UploadFilenameService uploadFilenameService;
    private final SecureRandom random = new SecureRandom();
    private final CommitJobRepository commitJobRepository;
    private final List<AlbumResultsSource> resultSources;
    private final StarIndex starIndex;

    public Mutation(final UserManager userManager, final AuthorizationManager authorizationManager,
            final QueryContextSupplier queryContextSupplier, final DataViewService dataViewService,
            final AlbumList albumList, final UploadFilenameService uploadFilenameService,
            final CommitJobRepository commitJobRepository, final List<AlbumResultsSource> resultSources,
            final StarIndex starIndex) {
        this.resultSources = resultSources;
        this.starIndex = starIndex;
        this.userManager = userManager;
        this.authorizationManager = authorizationManager;
        this.queryContextSupplier = queryContextSupplier;
        this.dataViewService = dataViewService;
        this.albumList = albumList;
        this.uploadFilenameService = uploadFilenameService;
        this.commitJobRepository = commitJobRepository;
    }

    @NotNull
    private static <K, V> BiFunction<K, Function<V, V>, Function<V, V>> mergeFunction(
            final Function<V, V> updateFunction) {
        return (id, existingFunction) -> {
            if (existingFunction == null)
                return updateFunction;
            return existingFunction.andThen(updateFunction);
        };
    }

    private static Updater.CommitContext createCommitContext(final QueryContext queryContext, final String operation) {
        final Updater.CommitContext.CommitContextBuilder builder = Updater.CommitContext.builder().message(operation);
        queryContext.getCurrentUser().map(User::getUserData).ifPresent(user -> {
            builder.username(user.getName());
            builder.email(user.getEmail());
        });
        return builder.build();
    }

    @NotNull
    private static MutationData convertMutationData(final Map<String, Map<String, String>> e) {
        final Map<String, String> addKeywordMutationMap = e.get("addKeywordMutation");
        final AddKeywordMutation addKeywordMutation;
        if (addKeywordMutationMap != null) {
            final UUID albumId = UUID.fromString(addKeywordMutationMap.get("albumId"));
            final String albumEntryId = addKeywordMutationMap.get("albumEntryId");
            final String keyword = addKeywordMutationMap.get("keyword");
            addKeywordMutation = new AddKeywordMutation(albumId, albumEntryId, keyword);
        } else
            addKeywordMutation = null;
        final Map<String, String> removeKeywordMutationMap = e.get("removeKeywordMutation");
        final RemoveKeywordMutation removeKeywordMutation;
        if (removeKeywordMutationMap != null) {
            final UUID albumId = UUID.fromString(removeKeywordMutationMap.get("albumId"));
            final String albumEntryId = removeKeywordMutationMap.get("albumEntryId");
            final String keyword = removeKeywordMutationMap.get("keyword");
            removeKeywordMutation = new RemoveKeywordMutation(albumId, albumEntryId, keyword);
        } else
            removeKeywordMutation = null;
        return new MutationData(addKeywordMutation, removeKeywordMutation);
    }

    @MutationMapping
    public Mono<UserReference> createUser(@Argument("id") AuthenticationId authenticationId) {
        return queryContextSupplier.createContext().filter(QueryContext::canUserManageUsers)
                .flatMap(queryContext -> dataViewService.getPendingRequest(authenticationId)
                        .flatMap(baseRequest -> userManager.createNewUser(baseRequest,
                                createCommitContext(queryContext, "create user")))
                        /*
                         * .log( "created", Level.INFO, SignalType.REQUEST, SignalType.ON_COMPLETE, SignalType.ON_NEXT,
                         * SignalType.ON_ERROR)
                         */ .flatMap(user -> Flux.merge(dataViewService.removePendingAccessRequest(authenticationId)
                        /*
                         * .log( "remove pending", Level.INFO, SignalType.REQUEST, SignalType.ON_COMPLETE,
                         * SignalType.ON_NEXT, SignalType.ON_ERROR)
                         */ , dataViewService.updateUserData()
                        /*
                         * .log( "update users", Level.INFO, SignalType.REQUEST, SignalType.ON_COMPLETE,
                         * SignalType.ON_NEXT, SignalType.ON_ERROR)
                         */ ).then(Mono.just(user)))
                        .map(u -> new UserReference(u.getId(), u.getUserData(), queryContext)));
    }

    /**
     * Links the login of a pending access request (for example the one of a second identity provider) to an existing
     * user, so that the user gets the same rights with both logins. The request is removed afterwards.
     */
    @MutationMapping
    public Mono<AuthenticationChangeResult> assignRequestToUser(@Argument("id") final AuthenticationId authenticationId,
            @Argument final UUID userId) {
        return queryContextSupplier.createContext().flatMap(queryContext -> {
            if (!queryContext.canUserManageUsers()) {
                return Mono.just(AuthenticationChangeResult.failed(AuthenticationChangeError.NOT_ALLOWED));
            }
            return dataViewService.getPendingRequest(authenticationId).flatMap(request -> dataViewService
                    .findUserForAuthentication(authenticationId).hasElements().flatMap(assigned -> {
                        if (assigned) {
                            return Mono.just(
                                    AuthenticationChangeResult.failed(AuthenticationChangeError.ALREADY_ASSIGNED));
                        }
                        return userManager.loadUser(userId).flatMap(existing -> userManager
                                .context(
                                        userId,
                                        user -> user
                                                .toBuilder()
                                                .authentications(
                                                        withAuthentication(user.getAuthentications(), authenticationId))
                                                .build(),
                                        createCommitContext(queryContext, "assign login to user " + userId))
                                .flatMap(user -> Flux
                                        .merge(dataViewService.removePendingAccessRequest(authenticationId),
                                                dataViewService.updateUserData())
                                        .then(Mono.just(AuthenticationChangeResult.ok(
                                                new UserReference(user.getId(), user.getUserData(), queryContext))))))
                                .defaultIfEmpty(
                                        AuthenticationChangeResult.failed(AuthenticationChangeError.USER_NOT_FOUND));
                    })).defaultIfEmpty(AuthenticationChangeResult.failed(AuthenticationChangeError.REQUEST_NOT_FOUND));
        }).defaultIfEmpty(AuthenticationChangeResult.failed(AuthenticationChangeError.NOT_ALLOWED));
    }

    /** Removes one login of a user, for example one that was linked by mistake. The last login cannot be removed. */
    @MutationMapping
    public Mono<AuthenticationChangeResult> removeAuthentication(@Argument final UUID userId,
            @Argument("id") final AuthenticationId authenticationId) {
        return queryContextSupplier.createContext().flatMap(queryContext -> {
            if (!queryContext.canUserManageUsers()) {
                return Mono.just(AuthenticationChangeResult.failed(AuthenticationChangeError.NOT_ALLOWED));
            }
            return userManager.loadUser(userId).flatMap(existing -> {
                final Set<AuthenticationId> logins = existing.getAuthentications();
                if (logins == null || !logins.contains(authenticationId)) {
                    return Mono.just(AuthenticationChangeResult.failed(AuthenticationChangeError.NOT_ASSIGNED));
                }
                if (logins.size() <= 1) {
                    return Mono.just(AuthenticationChangeResult.failed(AuthenticationChangeError.LAST_AUTHENTICATION));
                }
                return userManager
                        .context(userId,
                                user -> user.toBuilder()
                                        .authentications(
                                                withoutAuthentication(user.getAuthentications(), authenticationId))
                                        .build(),
                                createCommitContext(queryContext, "remove login of user " + userId))
                        .flatMap(user -> dataViewService.updateUserData().then(Mono.just(AuthenticationChangeResult
                                .ok(new UserReference(user.getId(), user.getUserData(), queryContext)))));
            }).defaultIfEmpty(AuthenticationChangeResult.failed(AuthenticationChangeError.USER_NOT_FOUND));
        }).defaultIfEmpty(AuthenticationChangeResult.failed(AuthenticationChangeError.NOT_ALLOWED));
    }

    static Set<AuthenticationId> withAuthentication(final Set<AuthenticationId> logins, final AuthenticationId added) {
        final Set<AuthenticationId> result = new HashSet<>(logins == null ? Set.of() : logins);
        result.add(added);
        return result;
    }

    static Set<AuthenticationId> withoutAuthentication(final Set<AuthenticationId> logins,
            final AuthenticationId removed) {
        final Set<AuthenticationId> result = new HashSet<>(logins == null ? Set.of() : logins);
        result.remove(removed);
        return result;
    }

    @MutationMapping
    public Mono<GroupReference> createGroup(@Argument String name) {
        return queryContextSupplier.createContext().filter(QueryContext::canUserManageUsers)
                .flatMap(queryContext -> userManager
                        .createNewGroup(name, createCommitContext(queryContext, "create group " + name))
                        // the group list is read from the index, so it has to be current when the client asks for it
                        .flatMap(group -> dataViewService.updateUserData().thenReturn(group))
                        .map(group -> new GroupReference(group.getId(), queryContext, Mono.just(group))));
    }

    @MutationMapping
    public Mono<UpdateResult> updateCredentials(@Argument CredentialUpgrade update) {
        return queryContextSupplier.createContext().filter(QueryContext::canUserManageUsers).flatMap(queryContext -> {
            Map<UUID, Function<User, User>> userMutations = new HashMap<>();
            if (update.getUserUpdates() != null)
                for (SingleUserUpdate userUpdate : update.getUserUpdates()) {
                    userMutations.compute(userUpdate.getUserId(), mergeFunction(userUpdate.isMember()
                            ? (user -> user.toBuilder()
                                    .visibleAlbums(Stream.concat(user.getVisibleAlbums().stream(),
                                            Stream.of(userUpdate.getAlbumId())).collect(Collectors.toSet()))
                                    .build())
                            : (user -> user.toBuilder().visibleAlbums(user.getVisibleAlbums().stream()
                                    .filter(aid -> !userUpdate.getAlbumId().equals(aid)).collect(Collectors.toSet()))
                                    .build())));
                }
            if (update.getGroupMembershipUpdates() != null)
                for (SingleGroupMembershipUpdate groupMembershipUpdate : update.getGroupMembershipUpdates()) {
                    final Function<User, User> updateFunction;
                    final UUID groupId = groupMembershipUpdate.getGroupId();
                    updateFunction = groupMembershipUpdate.isMember()
                            ? (user -> user.toBuilder()
                                    .groupMembership(GroupMemberships.add(user.getGroupMembership(), groupId,
                                            groupMembershipUpdate.getFrom(), groupMembershipUpdate.getUntil()))
                                    .build())
                            : (user -> user.toBuilder()
                                    .groupMembership(GroupMemberships.remove(user.getGroupMembership(), groupId,
                                            groupMembershipUpdate.getFrom(), groupMembershipUpdate.getUntil()))
                                    .build());
                    userMutations.compute(groupMembershipUpdate.getUserId(), mergeFunction(updateFunction));
                }
            Map<UUID, Function<ch.bergturbenthal.raoa.elastic.model.Group, ch.bergturbenthal.raoa.elastic.model.Group>> groupMutations = new HashMap<>();
            if (update.getGroupUpdates() != null)
                for (SingleGroupUpdate groupUpdate : update.getGroupUpdates()) {
                    groupMutations
                            .compute(groupUpdate.getGroupId(),
                                    mergeFunction(
                                            groupUpdate.isMember()
                                                    ? (group -> group
                                                            .toBuilder()
                                                            .visibleAlbums(Stream
                                                                    .concat(group.getVisibleAlbums().stream(), Stream
                                                                            .of(groupUpdate.getAlbumId()))
                                                                    .collect(Collectors.toSet()))
                                                            .build())
                                                    : (group -> group.toBuilder()
                                                            .visibleAlbums(group.getVisibleAlbums().stream().filter(
                                                                    aid -> !groupUpdate.getAlbumId().equals(aid))
                                                                    .collect(Collectors.toSet()))
                                                            .build())));
                }
            return Flux
                    .merge(Flux.fromIterable(userMutations.entrySet())
                            .flatMap(mutEntry -> userManager
                                    .context(mutEntry.getKey(), mutEntry.getValue(),
                                            createCommitContext(queryContext, "update user " + mutEntry.getKey()))
                                    .single(), 1)
                            .count(),
                            Flux.fromIterable(groupMutations.entrySet())
                                    .flatMap(mutEntry -> userManager.updateGroup(mutEntry.getKey(), mutEntry.getValue(),
                                            createCommitContext(queryContext, "update group " + mutEntry.getKey())), 1)
                                    .count())
                    .count().flatMap(c -> dataViewService.updateUserData().thenReturn(true)).onErrorResume(ex -> {
                        log.warn("Cannot update", ex);
                        return Mono.just(false);
                    });
        }).map(UpdateResult::new);
    }

    @MutationMapping
    public Mono<Boolean> removeUser(@Argument("id") UUID userId) {
        return queryContextSupplier.createContext()
                .flatMap(queryContext -> queryContext.canUserManageUsers()
                        ? userManager.removeUser(userId, createCommitContext(queryContext, "remove user"))
                                .flatMap(r -> dataViewService.updateUserData().thenReturn(r)).defaultIfEmpty(false)
                        : Mono.just(false));
    }

    /**
     * Deletes a group. The memberships of the users go first, so that no user keeps a reference to a group that does
     * not exist any more; the album visibility of the group is part of the group and goes with it.
     */
    @MutationMapping
    public Mono<Boolean> removeGroup(@Argument("id") UUID groupId) {
        return queryContextSupplier.createContext().filter(QueryContext::canUserManageUsers)
                .flatMap(queryContext -> userManager.listUsers()
                        .filter(user -> user.getGroupMembership().stream()
                                .anyMatch(membership -> groupId.equals(membership.getGroup())))
                        .concatMap(user -> userManager.context(user.getId(),
                                u -> u.toBuilder()
                                        .groupMembership(u.getGroupMembership().stream()
                                                .filter(membership -> !groupId.equals(membership.getGroup()))
                                                .collect(Collectors.toSet()))
                                        .build(),
                                createCommitContext(queryContext, "remove group " + groupId + " from user")))
                        .then(userManager.removeGroup(groupId,
                                createCommitContext(queryContext, "remove group " + groupId)))
                        .flatMap(removed -> dataViewService.updateUserData().thenReturn(removed)))
                .defaultIfEmpty(false);
    }

    @MutationMapping
    public Mono<RequestAccessResult> requestAccess(@Argument String comment) {
        return queryContextSupplier.createContext()
                .flatMap(queryContext -> queryContext.getAuthenticationState().map(s -> Tuples.of(queryContext, s)))
                .flatMap(TupleUtils.function((queryContext, authenticationState) -> {
                    final Optional<AuthenticationId> authenticationId = queryContext.currentAuthenticationId();
                    if (authenticationState == AuthenticationState.AUTHENTICATED && authenticationId.isPresent()) {
                        final PersonalUserData personalUserData = authorizationManager
                                .readPersonalUserData(queryContext.getSecurityContext());
                        final RequestAccess.RequestAccessBuilder builder = RequestAccess.builder();
                        builder.authenticationId(authenticationId.get());
                        builder.comment(comment);
                        builder.requestTime(Instant.now());

                        builder.userData(personalUserData);
                        return dataViewService.requestAccess(builder.build()).map(c -> RequestAccessResultCode.OK);
                    }
                    return Mono.just(authenticationState == AuthenticationState.AUTHORIZED
                            ? RequestAccessResultCode.ALREADY_ACCEPTED
                            : RequestAccessResultCode.NOT_LOGGED_IN);
                })).map(code -> new RequestAccessResult() {
                    @Override
                    public boolean isOk() {
                        return code.isOk();
                    }

                    @Override
                    public RequestAccessResultCode getResult() {
                        return code;
                    }
                });
    }

    @MutationMapping
    public Mono<Boolean> removeRequest(@Argument AuthenticationId id) {
        return queryContextSupplier.createContext().filter(QueryContext::canUserManageUsers)
                .flatMap(queryContext -> dataViewService.removePendingAccessRequest(id).thenReturn(true))
                .defaultIfEmpty(false);
    }

    @MutationMapping
    public Mono<UserReference> setCanManageUserFlag(@Argument UUID userId, @Argument boolean enabled) {
        return queryContextSupplier.createContext().filter(QueryContext::canUserManageUsers).flatMap(queryContext -> {
            return userManager
                    .context(userId, user -> user.toBuilder().superuser(enabled).build(),
                            createCommitContext(queryContext,
                                    queryContext.getCurrentUser().orElseThrow().getUserData().getName()
                                            + " setCanManageUser to " + enabled))
                    .flatMap(user -> dataViewService.updateUserData().thenReturn(user))
                    .map(u -> new UserReference(u.getId(), u.getUserData(), queryContext));
        });
    }

    @MutationMapping
    public Mono<UserReference> setAlbumVisibility(@Argument UUID userId, @Argument UUID albumId,
            @Argument("visible") boolean enabled) {
        return queryContextSupplier.createContext().filter(QueryContext::canUserManageUsers)
                .flatMap(queryContext -> userManager.context(userId, user -> {
                    final Set<UUID> visibleAlbums = new HashSet<>(user.getVisibleAlbums());
                    if (enabled)
                        visibleAlbums.add(albumId);
                    else
                        visibleAlbums.remove(albumId);
                    return user.toBuilder().visibleAlbums(visibleAlbums).build();
                }, createCommitContext(queryContext,
                        queryContext.getCurrentUser().orElseThrow().getUserData().getName()
                                + (enabled ? " shows user " : " hides for user") + userId + " album " + albumId))
                        .flatMap(user -> dataViewService.updateUserData().thenReturn(user))
                        .map(u -> new UserReference(u.getId(), u.getUserData(), queryContext)));
    }

    @MutationMapping
    public Mono<UserReference> updateUser(@Argument UUID userId, @Argument UserUpdate update) {
        return queryContextSupplier.createContext().filter(QueryContext::canUserManageUsers)
                .flatMap(queryContext -> userManager.context(userId, user -> {
                    final User.UserBuilder userBuilder = user.toBuilder();
                    if (update.getVisibilityUpdates() != null) {
                        final Set<UUID> visibleAlbums = new HashSet<>(user.getVisibleAlbums());
                        for (UserVisibilityUpdate visibilityUpdate : update.getVisibilityUpdates()) {
                            if (visibilityUpdate.isVisibility()) {
                                visibleAlbums.add(visibilityUpdate.getAlbumId());
                            } else {
                                visibleAlbums.remove(visibilityUpdate.getAlbumId());
                            }
                        }
                        userBuilder.visibleAlbums(visibleAlbums);
                    }
                    if (update.getCanManageUsers() != null) {
                        userBuilder.superuser(update.getCanManageUsers());
                    }
                    if (update.getIsEditor() != null) {
                        userBuilder.editor(update.getIsEditor());
                    }
                    return userBuilder.build();
                }, createCommitContext(queryContext,
                        queryContext.getCurrentUser().orElseThrow().getUserData().getName() + " updates " + userId))
                        .flatMap(user -> dataViewService.updateUserData().then(Optional
                                .ofNullable(update.getRemoveTemporaryPasswords()).map(Flux::fromIterable)
                                .orElse(Flux.empty())
                                .flatMap(pwtitle -> dataViewService.deleteTemporaryPasswordsByUser(userId, pwtitle))
                                .then()).thenReturn(user))
                        .map(u -> new UserReference(u.getId(), u.getUserData(), queryContext)));
    }

    @MutationMapping
    public Mono<GroupReference> updateGroup(@Argument UUID groupId, @Argument GroupUpdate update) {

        return queryContextSupplier.createContext().filter(QueryContext::canUserManageUsers)
                .flatMap(queryContext -> userManager.updateGroup(groupId, group -> {
                    final ch.bergturbenthal.raoa.elastic.model.Group.GroupBuilder builder = group.toBuilder();
                    Optional.ofNullable(update.getNewName()).map(String::trim).filter(v -> !v.isEmpty())
                            .ifPresent(builder::name);
                    final HashMap<String, String> labels = new HashMap<>(
                            Objects.requireNonNullElse(group.getLabels(), Collections.emptyMap()));
                    Optional.ofNullable(update.getRemoveLabels())
                            .ifPresent(rem -> rem.forEach(labels.keySet()::remove));
                    Optional.ofNullable(update.getNewLabels()).stream().flatMap(Collection::stream)
                            .forEach(lv -> labels.put(lv.getLabelName(), lv.getLabelValue()));
                    builder.labels(labels);
                    return builder.build();
                }, createCommitContext(queryContext,
                        queryContext.getCurrentUser().orElseThrow().getUserData().getName() + " updates " + groupId))
                        .flatMap(user -> dataViewService.updateUserData().thenReturn(user.getId()))
                        .map(u -> new GroupReference(u, queryContext, dataViewService.findGroupById(u).cache())));
    }

    @MutationMapping
    public Mono<AlbumEntry> updateAlbumEntry(@Argument UUID albumId, @Argument String albumEntryId,
            @Argument AlbumEntryUpdate update) {
        final ObjectId entryId = ObjectId.fromString(albumEntryId);
        return queryContextSupplier.createContext()
                .filterWhen(context -> authorizationManager.canUserModifyAlbum(context.getSecurityContext(), albumId))
                .flatMap(queryContext -> albumList.getAlbum(albumId).flatMap(ga -> {
                    final Updater.CommitContext context = createCommitContext(queryContext, "updateAlbumEntry");
                    return ga.filenameOfObject(entryId).map(filename -> filename + ".xmp")
                            .flatMap(filename -> ga.readObject(filename).flatMap(ga::readXmpMeta)
                                    .switchIfEmpty(Mono.defer(() -> Mono.just(XMPMetaFactory.create())))
                                    .map(xmpMeta -> {
                                        final XmpWrapper xmpWrapper = new XmpWrapper(xmpMeta);
                                        update.getAddKeywords().forEach(xmpWrapper::addKeyword);
                                        update.getRemoveKeywords().forEach(xmpWrapper::removeKeyword);
                                        return xmpMeta;
                                    }).flatMap(
                                            xmpMeta -> ga.writeXmpMeta(filename, xmpMeta, context).map(ok -> xmpMeta)));
                }).flatMap(xmpMeta -> dataViewService.updateKeyword(albumId, entryId, xmpMeta))
                        .map(e -> new AlbumEntry(
                                new Album(albumId, queryContext, dataViewService.readAlbum(albumId).cache()),
                                e.getEntryId().name(), e)));
    }

    /**
     * Reads the external sources of the album (competition results, riders) now instead of waiting for the coordinator;
     * true if one of them has data afterwards.
     */
    @MutationMapping
    public Mono<Boolean> refreshAlbumResults(@Argument UUID albumId) {
        return queryContextSupplier.createContext().filterWhen(queryContext -> canModifyAlbum(queryContext, albumId))
                .flatMap(
                        queryContext -> albumList.getAlbum(albumId)
                                .flatMap(ga -> Flux.fromIterable(resultSources)
                                        .concatMap(source -> source.refreshNow(ga)).hasElements()))
                .defaultIfEmpty(false);
    }

    /**
     * The stars of the signed-in user in an album ({@link StarFiles}): only an editor with access to the album, like
     * the tags. An added id must be a photo or video of the album; a removed one need not (the photo may be gone).
     */
    @MutationMapping
    public Mono<List<String>> setStars(@Argument UUID albumId, @Argument List<String> add,
            @Argument List<String> remove) {
        final Set<String> added = add.stream().map(id -> id.toLowerCase(Locale.ROOT)).collect(Collectors.toSet());
        final Set<String> removed = remove.stream().map(id -> id.toLowerCase(Locale.ROOT)).collect(Collectors.toSet());
        return queryContextSupplier.createContext().filter(queryContext -> queryContext.getCurrentUser().isPresent())
                .filterWhen(queryContext -> canModifyAlbum(queryContext, albumId))
                .flatMap(queryContext -> albumList.getAlbum(albumId).flatMap(album -> {
                    final UUID user = queryContext.getCurrentUser().orElseThrow().getId();
                    final Mono<Set<String>> unknown = added.isEmpty() ? Mono.just(Set.of())
                            : album.listFiles(ElasticSearchDataViewService.MEDIA_FILE_FILTER)
                                    .map(file -> file.getFileId().name()).collect(Collectors.toSet())
                                    .map(present -> added.stream().filter(id -> !present.contains(id))
                                            .collect(Collectors.toSet()));
                    final Set<String> changed = new HashSet<>(added);
                    changed.addAll(removed);
                    return unknown
                            .flatMap(missing -> missing.isEmpty()
                                    ? StarFiles.update(album, user, added, removed,
                                            createCommitContext(queryContext, "set stars"))
                                    : Mono.<SortedSet<String>> error(
                                            new IllegalArgumentException("Not in the album: " + missing)))
                            // the index at once, so that the person finds the stars over all albums (the poller
                            // brings it in step with the files after the next version anyway)
                            .flatMap(stars -> starIndex.updateUser(albumId, user, stars, changed).onErrorResume(ex -> {
                                log.warn("Cannot index the stars of " + albumId, ex);
                                return Mono.just(0L);
                            }).thenReturn(stars));
                })).map(List::copyOf);
    }

    @MutationMapping
    public Mono<Album> updateAlbum(@Argument UUID albumId, @Argument AlbumUpdate update) {
        return queryContextSupplier.createContext().filterWhen(queryContext -> canModifyAlbum(queryContext, albumId))
                .flatMap(queryContext -> {
                    final Updater.CommitContext context = createCommitContext(queryContext, "updateAlbum");
                    return albumList.getAlbum(albumId).flatMap(ga -> ga.updateMetadata(albumMeta -> {
                        final AlbumMeta.AlbumMetaBuilder builder = albumMeta.toBuilder();
                        Optional.ofNullable(update.getNewAlbumTitle()).map(String::trim).filter(v -> !v.isEmpty())
                                .ifPresent(builder::albumTitle);
                        Optional.ofNullable(update.getNewTitleEntry()).ifPresent(builder::titleEntry);
                        final HashMap<String, String> labels = new HashMap<>(
                                Objects.requireNonNullElse(albumMeta.getLabels(), Collections.emptyMap()));
                        Optional.ofNullable(update.getRemoveLabels()).ifPresent(rem -> labels.keySet().removeAll(rem));
                        Optional.ofNullable(update.getNewLabels()).stream().flatMap(Collection::stream)
                                .forEach(lv -> labels.put(lv.getLabelName(), lv.getLabelValue()));
                        builder.labels(labels);
                        return builder.build();
                    }, context).map(ok -> ga)).flatMap(ga -> {
                        if (update.getAutoadd() != null)
                            return ga.updateAutoadd(update.getAutoadd().stream().map(OffsetDateTime::toInstant)
                                    .collect(Collectors.toList()), context);
                        return Mono.just(true);
                    }).map(c -> new Album(albumId, queryContext, dataViewService.readAlbum(albumId).cache()));
                }).doOnError(ex -> log.warn("Cannot update " + update, ex));
    }

    @MutationMapping
    public Flux<ImportedFile> commitImport(@Argument List<Map<String, Object>> files) {
        return queryContextSupplier.createContext().filter(QueryContext::canUserEditData).flatMapMany(context -> {
            Function<UUID, Mono<Boolean>> authorizer = id -> authorizationManager
                    .canUserModifyAlbum(context.getSecurityContext(), id);
            final FileImporter importer = albumList.createImporter(createCommitContext(context, "import files"));
            return Flux.fromIterable(() -> files.stream().map(fileData -> {
                String fileId = (String) fileData.get("fileId");
                final String filename = (String) fileData.get("filename");
                Number size = (Number) fileData.get("size");
                return new ImportFile(UUID.fromString(fileId), filename, size.longValue());
            }).map(file -> {
                final File uploadFile = uploadFilenameService.createTempUploadFile(file.getFileId());
                if (uploadFile.exists() && uploadFile.length() == file.getSize())
                    return Optional.of(Tuples.of(file, uploadFile));
                return Optional.<Tuple2<ImportFile, File>> empty();
            }).filter(Optional::isPresent).map(Optional::get).iterator()).flatMap(t -> {
                final File tempFile = t.getT2();
                final String filename = t.getT1().getFilename();
                final Mono<Tuple2<UUID, ObjectId>> importResult = importer.importFile(tempFile.toPath(), filename,
                        authorizer);
                return importResult.map(t2 -> Tuples.of(t2.getT1(), t2.getT2(), t.getT1().getFileId()));
            }, 5).collectList().flatMap(fileList -> importer.commitAll().map(done -> fileList))
                    .flatMap(list -> dataViewService
                            .updateAlbums(Flux.fromIterable(list).map(Tuple2::getT1).distinct().flatMap(
                                    it -> albumList.getAlbum(it).map(ga -> new AlbumList.FoundAlbum(it, ga)), 10))
                            .thenReturn(list))
                    .flatMapIterable(Function.identity()).flatMap(t -> {
                        final UUID fileId = t.getT3();
                        final UUID albumId = t.getT1();
                        final ObjectId entryId = t.getT2();
                        return dataViewService.loadEntry(albumId, entryId)
                                .map(entryData -> new AlbumEntry(
                                        new Album(albumId, context, dataViewService.readAlbum(albumId).cache()),
                                        entryId.name(), entryData))
                                .map(entry -> new ImportedFile(fileId, entry));
                    }, 20);
        }).doOnError(ex -> log.warn("Cannot commit import", ex));
    }

    @MutationMapping
    public Mono<Album> createAlbum(@Argument List<String> path, @Argument List<OffsetDateTime> autoadd) {
        return queryContextSupplier.createContext().filter(QueryContext::canUserEditData)
                .flatMap(queryContext -> albumList.createAlbum(path).flatMap(albumId -> {
                    // Set the autoadd times right here: a separate updateAlbum request may reach another instance
                    // which does not know the new album yet (the album list is cached for some minutes).
                    final Mono<Boolean> autoaddStored = autoadd == null || autoadd.isEmpty() ? Mono.just(true)
                            : albumList.getAlbum(albumId)
                                    .flatMap(ga -> ga.updateAutoadd(
                                            autoadd.stream().map(OffsetDateTime::toInstant)
                                                    .collect(Collectors.toList()),
                                            createCommitContext(queryContext, "createAlbum")));
                    return autoaddStored.then(grantCreator(queryContext, albumId))
                            .thenReturn(new Album(albumId, queryContext, dataViewService.readAlbum(albumId).cache()));
                }));
    }

    /**
     * The album as editor: title, labels, cover, autoadd, results. Who may see an album stays with the managers of the
     * users ({@link #updateCredentials}).
     */
    private Mono<Boolean> canModifyAlbum(final QueryContext queryContext, final UUID albumId) {
        return authorizationManager.canUserModifyAlbum(queryContext.getSecurityContext(), albumId)
                .defaultIfEmpty(false);
    }

    /**
     * An editor who creates an album gets it among his visible albums: a new album has no photos and so no time, no
     * group shows it, and without it he could neither import into it nor set its autoadd until a manager of the users
     * shared it. The only right the server hands out by itself; whoever reads everything needs nothing.
     */
    Mono<Void> grantCreator(final QueryContext queryContext, final UUID albumId) {
        return Mono
                .justOrEmpty(queryContext.getCurrentUser()).filter(
                        user -> !user.isSuperuser() && !user.isReadAll()
                                && !Objects.requireNonNullElse(user.getVisibleAlbums(), Set.<UUID> of())
                                        .contains(albumId))
                .flatMap(
                        user -> userManager
                                .context(
                                        user.getId(),
                                        stored -> stored.toBuilder()
                                                .visibleAlbums(Stream
                                                        .concat(Objects.requireNonNullElse(stored.getVisibleAlbums(),
                                                                Set.<UUID> of()).stream(), Stream.of(albumId))
                                                        .collect(Collectors.toSet()))
                                                .build(),
                                        createCommitContext(queryContext, "creator of album " + albumId))
                                .then(dataViewService.updateUserData()))
                .then();
    }

    @MutationMapping
    public Mono<CreatedTemporaryPassword> createTemporaryPassword(@Argument Long duration, @Argument String title) {

        return queryContextSupplier.createContext().filter(c -> c.getCurrentUser().isPresent())
                .flatMap(context -> context.getCurrentUser().map(user -> {
                    final Duration passwordTimeout = Optional.ofNullable(duration).filter(d -> d > 0)
                            .filter(d -> user.isSuperuser() ? d < SUPERUSER_MAX_DURATION.toSeconds()
                                    : d < USER_MAX_DURATION.toSeconds())
                            .map(Duration::ofSeconds).orElse(Duration.ofMinutes(5));
                    final UUID userId = user.getId();

                    String password = random.ints(0, 62).mapToObj(i -> {
                        if (i < 26) {
                            return (char) ('A' + i);
                        }
                        if (i < 52) {
                            return (char) ('a' + i - 26);
                        }
                        return (char) ('0' + i - 52);
                    }).limit(40).collect(StringBuilder::new, StringBuilder::append, StringBuilder::append).toString();
                    return dataViewService
                            .createTemporaryPassword(userId, title, password, Instant.now().plus(passwordTimeout))
                            .map(saved -> CreatedTemporaryPassword.from(saved, password));
                }).orElse(Mono.empty()));
    }

    @MutationMapping
    public Mono<MutationResult> mutate(@Argument List<Map<String, Map<String, String>>> updates) {
        final Iterable<? extends MutationData> upd2 = updates.stream().map(Mutation::convertMutationData)
                .collect(Collectors.toList());
        return queryContextSupplier.createContext().flatMap(queryContext -> {
            final SecurityContext securityContext = queryContext.getSecurityContext();
            Map<UUID, AlbumMutations> mutationsPerAlbum = new HashMap<>();
            BiFunction<UUID, String, AlbumEntryMutations> entryMutations = (albumId, entryId) -> mutationsPerAlbum
                    .computeIfAbsent(albumId, k -> new AlbumMutations(new HashMap<>())).getEntryMutations()
                    .computeIfAbsent(ObjectId.fromString(entryId),
                            k -> new AlbumEntryMutations(new HashSet<>(), new HashSet<>()));
            for (MutationData mutation : upd2) {
                final AddKeywordMutation addKeywordMutation = mutation.getAddKeywordMutation();
                if (addKeywordMutation != null) {
                    final AlbumEntryMutations albumEntryMutations = entryMutations
                            .apply(addKeywordMutation.getAlbumId(), addKeywordMutation.getAlbumEntryId());
                    albumEntryMutations.getAddKeywords().add(addKeywordMutation.getKeyword());
                    albumEntryMutations.getRemoveKeywords().remove(addKeywordMutation.getKeyword());
                }
                final RemoveKeywordMutation removeKeywordMutation = mutation.getRemoveKeywordMutation();
                if (removeKeywordMutation != null) {
                    final AlbumEntryMutations albumEntryMutations = entryMutations
                            .apply(removeKeywordMutation.getAlbumId(), removeKeywordMutation.getAlbumEntryId());
                    albumEntryMutations.getRemoveKeywords().add(removeKeywordMutation.getKeyword());
                    albumEntryMutations.getAddKeywords().remove(removeKeywordMutation.getKeyword());
                }
            }
            final Updater.CommitContext context = createCommitContext(queryContext, "mutate");

            return Flux.fromIterable(mutationsPerAlbum.entrySet()).flatMap(albumEntry -> authorizationManager
                    .canUserModifyAlbum(securityContext, albumEntry.getKey()).flatMapMany(modificationAllowed -> {
                        if (!modificationAllowed) {
                            return Mono.just(MutationResult.builder().modifiedEntries(Collections.emptyList())
                                    .errors(Collections.singletonList(
                                            new MutationError(albumEntry.getKey(), null, "User cannot modify album")))
                                    .build());
                        }
                        final Map<ObjectId, AlbumEntryMutations> albumEntryMutations = albumEntry.getValue()
                                .getEntryMutations();
                        final UUID albumId = albumEntry.getKey();
                        return albumList.getAlbum(albumId)
                                .flatMapMany(ga -> ga.createUpdater().flatMapMany(updater -> Flux
                                        .fromIterable(albumEntryMutations.entrySet()).flatMap(albumEntryMutation -> {
                                            final ObjectId entryId = albumEntryMutation.getKey();
                                            return ga.filenameOfObject(entryId).map(filename -> filename + ".xmp")
                                                    .flatMap(filename -> ga.readObject(filename)
                                                            .flatMap(ga::readXmpMeta)
                                                            .switchIfEmpty(Mono
                                                                    .defer(() -> Mono.just(XMPMetaFactory.create())))
                                                            .<Optional<XMPMeta>> map(xmpMeta -> {
                                                                final XmpWrapper xmpWrapper = new XmpWrapper(xmpMeta);
                                                                final boolean addResult = albumEntryMutation.getValue()
                                                                        .getAddKeywords().stream()
                                                                        .map(xmpWrapper::addKeyword)
                                                                        .collect(AtomicBoolean::new,
                                                                                BOOLEAN_ACCUMULATOR, BOOLEAN_COMBINER)
                                                                        .get();

                                                                final boolean removeResult = albumEntryMutation
                                                                        .getValue().getRemoveKeywords().stream()
                                                                        .map(xmpWrapper::removeKeyword)
                                                                        .collect(AtomicBoolean::new,
                                                                                BOOLEAN_ACCUMULATOR, BOOLEAN_COMBINER)
                                                                        .get();
                                                                if (addResult || removeResult)
                                                                    return Optional.of(xmpMeta);
                                                                else
                                                                    return Optional.empty();
                                                            }).filter(Optional::isPresent).map(Optional::get)
                                                            .flatMap(xmpMeta -> ga
                                                                    .writeXmpMeta(filename, xmpMeta, updater)
                                                                    .<ModifiedFileOrError> map(ok -> ModifiedFile
                                                                            .builder().albumId(albumId).entryId(entryId)
                                                                            .metadata(xmpMeta).build()))
                                                            .onErrorResume(ex -> {
                                                                log.warn("Cannot write meta of " + albumId + ", "
                                                                        + albumEntry.getKey(), ex);
                                                                return Mono
                                                                        .<ModifiedFileOrError> just(EntryError.builder()
                                                                                .error(new MutationError(albumId,
                                                                                        entryId.getName(),
                                                                                        "Cannot write meta of "
                                                                                                + albumId + ", "
                                                                                                + entryId))
                                                                                .build());
                                                            }));
                                        })
                                        .publish(in -> Flux.merge(
                                                in.filter(entry -> entry instanceof EntryError).cast(EntryError.class)
                                                        .map(EntryError::getError).collectList()
                                                        .map(errorList -> MutationResult.builder()
                                                                .modifiedEntries(Collections.emptyList())
                                                                .errors(errorList).build()),
                                                in.filter(entry -> entry instanceof ModifiedFile)
                                                        .cast(ModifiedFile.class).collectList()
                                                        .flatMapMany(modifiedList -> updater.commit(context)
                                                                .flatMapMany(commitOk -> {
                                                                    if (!commitOk) {
                                                                        return Mono.just(MutationResult.builder()
                                                                                .modifiedEntries(
                                                                                        Collections.emptyList())
                                                                                .errors(modifiedList.stream()
                                                                                        .map(file -> new MutationError(
                                                                                                file.getAlbumId(),
                                                                                                file.getEntryId()
                                                                                                        .getName(),
                                                                                                "Cannot commit"))
                                                                                        .collect(Collectors.toList()))
                                                                                .build());
                                                                    }
                                                                    final Album album = new Album(albumId, queryContext,
                                                                            dataViewService.readAlbum(albumId).cache());
                                                                    return Flux.fromIterable(modifiedList)
                                                                            .flatMap(mut -> dataViewService
                                                                                    .updateKeyword(mut.getAlbumId(),
                                                                                            mut.getEntryId(),
                                                                                            mut.getMetadata()),
                                                                                    3)
                                                                            .map(entryData -> new AlbumEntry(album,
                                                                                    entryData.getEntryId().getName(),
                                                                                    entryData))
                                                                            .collectList()
                                                                            .map(albumEntryList -> MutationResult
                                                                                    .builder()
                                                                                    .modifiedEntries(albumEntryList)
                                                                                    .errors(Collections.emptyList())
                                                                                    .build());
                                                                }))))));
                    }), 1).collect(() -> MutationResult.builder().modifiedEntries(new ArrayList<>())
                            .errors(new ArrayList<>()).build(), (result, mutation) -> {
                                result.getErrors().addAll(mutation.getErrors());
                                result.getModifiedEntries().addAll(mutation.getModifiedEntries());
                            });
        });
    }

    @MutationMapping
    public Mono<CommitJob> enqueueCommit(@Argument CommitData data) {
        return queryContextSupplier.createContext().flatMap(queryContext -> {
            final SecurityContext securityContext = queryContext.getSecurityContext();
            final UUID albumId = data.getAlbumId();
            return authorizationManager.canUserModifyAlbum(securityContext, albumId).filter(canCommit -> canCommit)
                    .flatMap(canCommit -> {
                        final PersonalUserData userData = queryContext.getCurrentUser().map(User::getUserData)
                                .orElseThrow(() -> new RuntimeException("No user data found"));
                        final String name = userData.getName();
                        final String email = userData.getEmail();

                        final CommitJob commitJob = CommitJob.builder().commitJobId(UUID.randomUUID()).username(name)
                                .usermail(email).currentPhase(CommitJob.State.READY).currentStep(0).totalStepCount(0)
                                .files(data.getFiles().stream().map(file -> new CommitJob.ImportFile(file.getFileId(),
                                        file.getFilename(), file.getSize())).collect(Collectors.toList()))
                                .albumId(albumId).build();
                        return commitJobRepository.save(commitJob);
                    });
        });
    }

    private interface ModifiedFileOrError {
    }

    @Value
    private static class AlbumMutations {
        Map<ObjectId, AlbumEntryMutations> entryMutations;
    }

    @Value
    private static class AlbumEntryMutations {
        Set<String> addKeywords;
        Set<String> removeKeywords;
    }

    @Value
    @Builder
    private static class ModifiedFile implements ModifiedFileOrError {
        UUID albumId;
        ObjectId entryId;
        XMPMeta metadata;
    }

    @Value
    @Builder
    private static class EntryError implements ModifiedFileOrError {
        @NonNull
        MutationError error;
    }
}

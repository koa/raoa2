package ch.bergturbenthal.raoa.viewer.interfaces.graphql;

import ch.bergturbenthal.raoa.elastic.model.Peer;
import ch.bergturbenthal.raoa.elastic.model.PeerSyncState;
import ch.bergturbenthal.raoa.elastic.service.PeerService;
import ch.bergturbenthal.raoa.viewer.model.graphql.QueryContext;
import ch.bergturbenthal.raoa.viewer.service.peer.PairingException;
import ch.bergturbenthal.raoa.viewer.service.peer.PairingService;
import java.time.OffsetDateTime;
import java.time.ZoneOffset;
import java.time.Instant;
import java.util.Comparator;
import java.util.List;
import java.util.UUID;
import lombok.extern.slf4j.Slf4j;
import org.springframework.graphql.data.method.annotation.Argument;
import org.springframework.graphql.data.method.annotation.MutationMapping;
import org.springframework.graphql.data.method.annotation.QueryMapping;
import org.springframework.graphql.data.method.annotation.SchemaMapping;
import org.springframework.stereotype.Controller;
import reactor.core.publisher.Flux;
import reactor.core.publisher.Mono;

/** The instances that this one is paired with (see {@link Peer}). Only for the managers of the users. */
@Slf4j
@Controller
public class PeerGraphql {
    private static final String TYPE_NAME = "Peer";

    public record PeerReference(UUID id, String name, String baseUrl, OffsetDateTime createdAt, boolean paused) {
        static PeerReference of(final Peer peer) {
            return new PeerReference(peer.getId(), peer.getName(), peer.getBaseUrl(),
                    peer.getCreatedAt() == null ? null : peer.getCreatedAt().atOffset(ZoneOffset.UTC), peer.isPaused());
        }
    }

    /** The settings of the pairing and how the last run of the coordinator went (none yet: all zero). */
    public record PeerSyncResult(boolean enabled, Integer newAlbumLimit, OffsetDateTime newAlbumsSince,
            Integer parallelTransfers, OffsetDateTime lastRun, OffsetDateTime lastSuccess,
            PeerSyncState.Problem problem, int inSync, int updated, int ahead, int notSelected, int repacking,
            List<PeerSyncState.Conflict> conflicts, List<PeerSyncState.Failure> failures, SyncRun running) {
        private static OffsetDateTime time(final Instant instant) {
            return instant == null ? null : instant.atOffset(ZoneOffset.UTC);
        }

        static PeerSyncResult of(final Peer peer, final PeerSyncState state) {
            final OffsetDateTime since = time(peer.getNewAlbumsSince());
            if (state == null)
                return new PeerSyncResult(peer.isSyncEnabled(), peer.getNewAlbumLimit(), since,
                        peer.getParallelTransfers(), null, null, null, 0, 0, 0, 0, 0, List.of(), List.of(), null);
            return new PeerSyncResult(peer.isSyncEnabled(), peer.getNewAlbumLimit(), since, peer.getParallelTransfers(),
                    time(state.getLastRun()), time(state.getLastSuccess()), state.getProblem(), state.getInSync(),
                    state.getUpdated(), state.getAhead(), state.getNotSelected(),
                    state.getRepacking() == null ? 0 : state.getRepacking(),
                    state.getConflicts() == null ? List.of() : state.getConflicts(),
                    state.getFailures() == null ? List.of() : state.getFailures(), SyncRun.of(state, Instant.now()));
        }
    }

    /** A run going on (or one whose coordinator died: {@code alive} false). */
    public record SyncRun(OffsetDateTime since, OffsetDateTime lastSeen, boolean alive, int done, Integer total) {
        static SyncRun of(final PeerSyncState state, final Instant now) {
            if (state.getRunningSince() == null)
                return null;
            final Instant seen = state.getRunningSeen() == null ? state.getRunningSince() : state.getRunningSeen();
            return new SyncRun(state.getRunningSince().atOffset(ZoneOffset.UTC), seen.atOffset(ZoneOffset.UTC),
                    state.isAlive(now), state.getRunningDone() == null ? 0 : state.getRunningDone(),
                    state.getRunningTotal());
        }
    }

    public record PairingCodeResult(String code, OffsetDateTime validUntil, PairingException.Failure error) {
    }

    public record PairingResult(PeerReference peer, PairingException.Failure error) {
    }

    public record PeerStatusResult(boolean reachable, Integer albums, PairingException.Failure problem) {
    }

    private final QueryContextSupplier queryContextSupplier;
    private final PeerService peerService;
    private final PairingService pairingService;

    public PeerGraphql(final QueryContextSupplier queryContextSupplier, final PeerService peerService,
            final PairingService pairingService) {
        this.queryContextSupplier = queryContextSupplier;
        this.peerService = peerService;
        this.pairingService = pairingService;
    }

    private Mono<QueryContext> manager() {
        return queryContextSupplier.createContext().filter(QueryContext::canUserManageUsers);
    }

    @QueryMapping
    public Flux<PeerReference> peers() {
        return manager().flatMapMany(context -> peerService.listPeers().map(PeerReference::of)
                .sort(Comparator.comparing(PeerReference::name)));
    }

    /** Asks the other instance; a failure is the answer, not an error. */
    @SchemaMapping(typeName = TYPE_NAME)
    public Mono<PeerStatusResult> status(final PeerReference reference) {
        return manager().flatMap(context -> peerService.findPeer(reference.id())).flatMap(
                peer -> pairingService.status(peer).map(status -> new PeerStatusResult(true, status.albums(), null)))
                .onErrorResume(PairingException.class,
                        ex -> Mono.just(new PeerStatusResult(false, null, ex.getFailure())))
                .defaultIfEmpty(new PeerStatusResult(false, null, PairingException.Failure.REJECTED));
    }

    @SchemaMapping(typeName = TYPE_NAME)
    public Mono<PeerSyncResult> sync(final PeerReference reference) {
        return manager().flatMap(context -> peerService.findPeer(reference.id()))
                .flatMap(peer -> peerService.findSyncState(peer.getId()).map(state -> PeerSyncResult.of(peer, state))
                        .defaultIfEmpty(PeerSyncResult.of(peer, null)));
    }

    @MutationMapping
    public Mono<PairingCodeResult> createPairingCode(@Argument final String baseUrl) {
        return manager()
                .flatMap(context -> pairingService.invite(baseUrl)
                        .map(invitation -> new PairingCodeResult(invitation.code(),
                                invitation.validUntil().atOffset(ZoneOffset.UTC), null)))
                .onErrorResume(PairingException.class,
                        ex -> Mono.just(new PairingCodeResult(null, null, ex.getFailure())));
    }

    @MutationMapping
    public Mono<PairingResult> acceptPairingCode(@Argument final String code, @Argument final String baseUrl) {
        return manager()
                .flatMap(context -> pairingService.accept(code, baseUrl)
                        .map(peer -> new PairingResult(PeerReference.of(peer), null)))
                .onErrorResume(PairingException.class, ex -> {
                    log.info("Pairing failed: {} ({})", ex.getFailure(), ex.getMessage());
                    return Mono.just(new PairingResult(null, ex.getFailure()));
                });
    }

    @MutationMapping
    public Mono<Boolean> removePeer(@Argument final UUID id) {
        return manager()
                .flatMap(context -> peerService.findPeer(id).flatMap(peer -> peerService.remove(id)
                        .doOnSuccess(v -> log.info("Pairing with {} removed", peer.getName())).thenReturn(true)))
                .defaultIfEmpty(false);
    }

    @MutationMapping
    public Mono<PeerReference> setPeerPaused(@Argument final UUID id, @Argument final boolean paused) {
        return manager().flatMap(context -> peerService.findPeer(id))
                .flatMap(peer -> peerService.save(peer.toBuilder().paused(paused).build())).map(PeerReference::of);
    }

    @MutationMapping
    public Mono<PeerReference> setPeerSync(@Argument final UUID id, @Argument final boolean enabled,
            @Argument final Integer newAlbumLimit, @Argument final OffsetDateTime newAlbumsSince,
            @Argument final Integer parallelTransfers) {
        return manager().flatMap(context -> peerService.findPeer(id))
                .flatMap(peer -> peerService.save(peer.toBuilder().syncEnabled(enabled)
                        .newAlbumLimit(newAlbumLimit == null ? null : Math.max(0, newAlbumLimit))
                        .newAlbumsSince(newAlbumsSince == null ? null : newAlbumsSince.toInstant())
                        .parallelTransfers(
                                parallelTransfers == null ? null : Math.min(8, Math.max(1, parallelTransfers)))
                        .build()))
                .map(PeerReference::of);
    }

    @MutationMapping
    public Mono<PeerReference> syncPeerNow(@Argument final UUID id) {
        return manager().flatMap(context -> peerService.findPeer(id))
                .flatMap(peer -> peer.isSyncEnabled() && !peer.isPaused()
                        // the coordinator reads the note within seconds; a run in progress finishes first
                        ? peerService.recordChange(peer.getId(), Instant.now(), 0, true).thenReturn(peer)
                        : Mono.just(peer))
                .map(PeerReference::of);
    }
}

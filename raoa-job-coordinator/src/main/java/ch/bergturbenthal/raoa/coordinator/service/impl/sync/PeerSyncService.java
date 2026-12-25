package ch.bergturbenthal.raoa.coordinator.service.impl.sync;

import ch.bergturbenthal.raoa.coordinator.model.CoordinatorProperties;
import ch.bergturbenthal.raoa.elastic.model.Peer;
import ch.bergturbenthal.raoa.elastic.model.PeerChange;
import ch.bergturbenthal.raoa.elastic.model.PeerSyncState;
import ch.bergturbenthal.raoa.elastic.model.PeerSyncState.Problem;
import ch.bergturbenthal.raoa.elastic.service.PeerService;
import ch.bergturbenthal.raoa.elastic.service.impl.PeerCipher;
import ch.bergturbenthal.raoa.libs.properties.Properties;
import ch.bergturbenthal.raoa.libs.service.AlbumList;
import ch.bergturbenthal.raoa.libs.service.impl.TransferLease;
import ch.bergturbenthal.raoa.libs.sync.AlbumHead;
import ch.bergturbenthal.raoa.libs.sync.AlbumSynchronizer;
import ch.bergturbenthal.raoa.libs.sync.AlbumSynchronizer.AlbumResult;
import ch.bergturbenthal.raoa.libs.sync.AlbumSynchronizer.Outcome;
import ch.bergturbenthal.raoa.libs.sync.AlbumSynchronizer.Report;
import ch.bergturbenthal.raoa.libs.sync.JGitTransport;
import io.micrometer.core.instrument.Counter;
import io.micrometer.core.instrument.MeterRegistry;
import io.micrometer.core.instrument.Tags;
import io.micrometer.core.instrument.Timer;
import jakarta.annotation.PreDestroy;
import java.nio.file.Path;
import java.time.Clock;
import java.time.Duration;
import java.time.Instant;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.Optional;
import java.util.UUID;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.atomic.AtomicInteger;
import java.util.concurrent.atomic.AtomicLong;
import lombok.extern.slf4j.Slf4j;
import org.springframework.beans.factory.annotation.Autowired;
import org.springframework.scheduling.annotation.Scheduled;
import org.springframework.stereotype.Service;

/**
 * Fetches the albums of the paired instances (see {@link AlbumSynchronizer}). Every run goes through the pairings that
 * have the synchronization switched on and are not paused. The other instance does the same with ours, so both
 * directions are covered without pushing anything. The result of a run is kept per pairing ({@link PeerSyncState}) and
 * shown on the page of the pairings.
 */
@Slf4j
@Service
public class PeerSyncService {
    /** The access to the git servlet of the other instance; replaced in tests. */
    @FunctionalInterface
    public interface TransportFactory {
        AlbumSynchronizer.Transport create(String baseUrl, UUID peerId, String token);
    }

    private static final int MAX_FAILURES_KEPT = 50;
    private static final int MAX_MESSAGE_LENGTH = 300;

    private final PeerService peerService;
    private final PeerCipher cipher;
    private final PeerAlbumsClient albumsClient;
    private final AlbumList albumList;
    private final Path repositoryRoot;
    private final CoordinatorProperties.Sync settings;
    private final MeterRegistry meterRegistry;
    private final TransportFactory transportFactory;
    private final Clock clock;
    private final TransferLease lease = new TransferLease();
    private final Map<String, AtomicInteger> albumGauges = new ConcurrentHashMap<>();
    private final Map<String, AtomicLong> successGauges = new ConcurrentHashMap<>();
    private final Map<UUID, Instant> lastStart = new ConcurrentHashMap<>();
    /** per pairing: the commit that this instance fetched from it for an album, so that it does not tell it back */
    private final Map<UUID, Map<UUID, String>> fetchedFrom = new ConcurrentHashMap<>();
    /**
     * the runs going on now, per pairing: a second run (news arrives while the round is running) waits, and the sign of
     * life ({@link PeerSyncState#getRunningSeen()}) is written for each
     */
    private final Map<UUID, RunProgress> active = new ConcurrentHashMap<>();
    /** a sign of life and the result of the same run are never written at the same time */
    private final Object stateWrite = new Object();

    private static final class RunProgress {
        final Instant since;
        final AtomicInteger done = new AtomicInteger();
        volatile Integer total;

        RunProgress(final Instant since) {
            this.since = since;
        }
    }

    @Autowired
    public PeerSyncService(final PeerService peerService, final PeerCipher cipher, final PeerAlbumsClient albumsClient,
            final AlbumList albumList, final Properties properties, final CoordinatorProperties coordinatorProperties,
            final MeterRegistry meterRegistry) {
        this(peerService, cipher, albumsClient, albumList, properties.getRepository().toPath(),
                coordinatorProperties.getSync(), meterRegistry, JGitTransport::new, Clock.systemUTC());
    }

    PeerSyncService(final PeerService peerService, final PeerCipher cipher, final PeerAlbumsClient albumsClient,
            final AlbumList albumList, final Path repositoryRoot, final CoordinatorProperties.Sync settings,
            final MeterRegistry meterRegistry, final TransportFactory transportFactory, final Clock clock) {
        this.peerService = peerService;
        this.cipher = cipher;
        this.albumsClient = albumsClient;
        this.albumList = albumList;
        this.repositoryRoot = repositoryRoot;
        this.settings = settings;
        this.meterRegistry = meterRegistry;
        this.transportFactory = transportFactory;
        this.clock = clock;
    }

    @PreDestroy
    public void close() {
        lease.close();
    }

    /** All pairings, one after the other. A failure of one does not stop the others. */
    @Scheduled(initialDelayString = "PT1M", fixedDelayString = "${raoa.coordinator.sync.interval:PT10M}")
    public void run() {
        if (!settings.isEnabled())
            return;
        final List<Peer> peers = peerService.listPeers().collectList().block(Duration.ofMinutes(1));
        if (peers == null)
            return;
        for (final Peer peer : peers) {
            if (!peer.isSyncEnabled() || peer.isPaused())
                continue;
            try {
                if (trySync(peer).isEmpty())
                    log.info("The synchronization with {} is running already", peer.getName());
            } catch (RuntimeException e) {
                log.warn("The synchronization with {} failed", peer.getName(), e);
            }
        }
    }

    /**
     * Paired instances told this one that they have news: a run with each of them, without waiting for the round. At
     * most one run per {@code minGap} and pairing (the news stays until it has been handled), and never beside a run
     * with the same pairing (that one may have read the albums before the news).
     */
    @Scheduled(initialDelayString = "PT30S", fixedDelayString = "${raoa.coordinator.sync.change-check:PT10S}")
    public void runChanged() {
        if (!settings.isEnabled())
            return;
        try {
            final List<PeerChange> changes = peerService.findChanges().collectList().block(Duration.ofSeconds(30));
            if (changes == null)
                return;
            for (final PeerChange change : changes)
                handleChange(change);
        } catch (RuntimeException e) {
            log.warn("Cannot handle the news of paired instances", e);
        }
    }

    private void handleChange(final PeerChange change) {
        final Peer peer = peerService.findPeer(change.getPeerId()).block(Duration.ofSeconds(30));
        if (peer == null || !peer.isSyncEnabled() || peer.isPaused()) {
            // nothing to fetch from this one: the news is of no use
            peerService.clearChange(change).block(Duration.ofSeconds(30));
            return;
        }
        final Instant previousStart = lastStart.get(peer.getId());
        if (!change.isImmediately() && previousStart != null
                && previousStart.plus(settings.getMinGap()).isAfter(clock.instant()))
            return;
        try {
            log.info("{} {} ({} albums named)", peer.getName(), change.isImmediately() ? "is asked for" : "has news",
                    change.getAlbums());
            if (trySync(peer).isPresent())
                peerService.clearChange(change).block(Duration.ofSeconds(30));
        } catch (RuntimeException e) {
            log.warn("The synchronization with {} failed", peer.getName(), e);
        }
    }

    /** @return the result, empty if a run with this pairing is in progress */
    private Optional<PeerSyncState> trySync(final Peer peer) {
        final RunProgress run = new RunProgress(clock.instant());
        if (active.putIfAbsent(peer.getId(), run) != null)
            return Optional.empty();
        try {
            lastStart.put(peer.getId(), run.since);
            return Optional.of(sync(peer, run));
        } finally {
            // also when the run ends with an error that is not caught: the sign of life must stop
            active.remove(peer.getId(), run);
        }
    }

    /** @return true if the last run with this pairing fetched exactly this commit of the album: it has it */
    public boolean hasFetched(final UUID peerId, final UUID albumId, final String head) {
        final Map<UUID, String> fetched = fetchedFrom.get(peerId);
        return fetched != null && head != null && head.equals(fetched.get(albumId));
    }

    /**
     * Writes the sign of life of every run going on (the page of the pairings tells a running run from one whose
     * coordinator died by it).
     */
    @Scheduled(initialDelay = 30, fixedDelay = PeerSyncState.ALIVE_INTERVAL_SECONDS, timeUnit = java.util.concurrent.TimeUnit.SECONDS)
    public void tellRunning() {
        for (final UUID peerId : active.keySet())
            try {
                synchronized (stateWrite) {
                    final RunProgress run = active.get(peerId);
                    if (run == null)
                        continue;
                    final PeerSyncState current = peerService.findSyncState(peerId).block(Duration.ofSeconds(30));
                    final PeerSyncState.PeerSyncStateBuilder builder = current == null
                            ? PeerSyncState.builder().peerId(peerId)
                            : current.toBuilder();
                    peerService.saveSyncState(running(builder, run)).block(Duration.ofSeconds(30));
                }
            } catch (RuntimeException e) {
                log.warn("Cannot tell that the synchronization with {} is running", peerId, e);
            }
    }

    private PeerSyncState running(final PeerSyncState.PeerSyncStateBuilder builder, final RunProgress run) {
        return builder.runningSince(run.since).runningSeen(clock.instant()).runningDone(run.done.get())
                .runningTotal(run.total).build();
    }

    /**
     * One run with one pairing; the result is stored and returned.
     *
     * @throws IllegalStateException
     *             a run with this pairing is going on
     */
    public PeerSyncState sync(final Peer peer) {
        return trySync(peer).orElseThrow(
                () -> new IllegalStateException("A synchronization with " + peer.getName() + " is going on"));
    }

    private PeerSyncState sync(final Peer peer, final RunProgress run) {
        final Instant start = run.since;
        final Timer.Sample sample = Timer.start(meterRegistry);
        final PeerSyncState previous = Optional
                .ofNullable(peerService.findSyncState(peer.getId()).block(Duration.ofSeconds(30)))
                .map(PeerSyncState::finished).orElse(null);
        try {
            synchronized (stateWrite) {
                peerService.saveSyncState(running(
                        previous == null ? PeerSyncState.builder().peerId(peer.getId()) : previous.toBuilder(), run))
                        .block(Duration.ofSeconds(30));
            }
        } catch (RuntimeException e) {
            // only the display suffers
            log.warn("Cannot tell that the synchronization with {} started", peer.getName(), e);
        }
        PeerSyncState state;
        try {
            state = doSync(peer, previous, start, run);
        } catch (PeerAlbumsClient.ProblemException e) {
            log.warn("Cannot synchronize with {}: {} ({})", peer.getName(), e.getProblem(), e.getMessage());
            state = problem(peer, previous, start, e.getProblem());
        } catch (RuntimeException e) {
            log.warn("Cannot synchronize with {}", peer.getName(), e);
            state = problem(peer, previous, start, e instanceof NotConfigured ? Problem.NOT_CONFIGURED : Problem.ERROR);
        }
        sample.stop(Timer.builder("raoa.sync.run").description("Duration of a run with one paired instance")
                .tag("peer", peer.getName()).register(meterRegistry));
        publish(peer, state);
        synchronized (stateWrite) {
            // no sign of life after the result
            active.remove(peer.getId(), run);
            return peerService.saveSyncState(state.finished()).block(Duration.ofSeconds(30));
        }
    }

    private static class NotConfigured extends RuntimeException {
        NotConfigured(final String message) {
            super(message);
        }
    }

    private PeerSyncState doSync(final Peer peer, final PeerSyncState previous, final Instant start,
            final RunProgress run) throws PeerAlbumsClient.ProblemException {
        if (!cipher.isConfigured())
            throw new NotConfigured("raoa.peer.secret is not set");
        final String token;
        try {
            token = cipher.decrypt(peer.getOutboundToken());
        } catch (IllegalStateException e) {
            throw new NotConfigured(e.getMessage());
        }
        final List<AlbumHead> remote = albumsClient.albums(peer.getBaseUrl(), peer.getRemoteId(), token);
        final Map<UUID, Path> local = localAlbums();
        final AlbumSynchronizer synchronizer = new AlbumSynchronizer(repositoryRoot,
                transportFactory.create(peer.getBaseUrl(), peer.getRemoteId(), token),
                "refs/raoa/peer/" + peer.getId() + "/master", lease, settings.getAttempts(), settings.getRetryPause());
        final List<AlbumSynchronizer.KnownConflict> known = previous == null || previous.getConflicts() == null
                ? List.of()
                : previous.getConflicts().stream().map(
                        c -> new AlbumSynchronizer.KnownConflict(c.getAlbumId(), c.getLocalHead(), c.getRemoteHead()))
                        .toList();
        final int parallel = peer.getParallelTransfers() == null ? settings.getParallelTransfers()
                : Math.max(1, peer.getParallelTransfers());
        final Report report = synchronizer.sync(remote, local,
                new AlbumSynchronizer.Selection(peer.getNewAlbumLimit(), peer.getNewAlbumsSince()), known, parallel,
                new AlbumSynchronizer.Progress() {
                    @Override
                    public void planned(final int albums) {
                        run.total = albums;
                    }

                    @Override
                    public void done(final AlbumResult result) {
                        run.done.incrementAndGet();
                    }
                });
        log.info(
                "Synchronized with {}: {} in sync, {} updated, {} ahead, {} not selected, {} repacking there, {} conflicts, {} failed",
                peer.getName(), report.count(Outcome.IN_SYNC), report.count(Outcome.UPDATED),
                report.count(Outcome.AHEAD), report.count(Outcome.NOT_SELECTED), report.count(Outcome.REPACKING),
                report.count(Outcome.CONFLICT), report.count(Outcome.FAILED));
        final Map<UUID, String> fetched = fetchedFrom.computeIfAbsent(peer.getId(), id -> new ConcurrentHashMap<>());
        for (final AlbumResult album : report.albums())
            if (album.outcome() == Outcome.UPDATED || album.outcome() == Outcome.IN_SYNC)
                fetched.put(album.albumId(), album.remoteHead());
        if (report.count(Outcome.UPDATED) > 0) {
            // new albums and new commits: the next read of the list (here and in the poller) looks at the disk again
            albumList.resetCache();
        }
        return stateOf(peer, previous, start, report);
    }

    private Map<UUID, Path> localAlbums() {
        final Map<UUID, Path> result = new HashMap<>();
        albumList.listAlbums()
                .flatMap(found -> found.getAccess().getRepository()
                        .doOnNext(repository -> result.put(found.getAlbumId(), repository.getDirectory().toPath())))
                .collectList().block(Duration.ofMinutes(10));
        return result;
    }

    private PeerSyncState stateOf(final Peer peer, final PeerSyncState previous, final Instant start,
            final Report report) {
        final List<AlbumResult> failed = report.of(Outcome.FAILED);
        return PeerSyncState.builder().peerId(peer.getId()).lastRun(start)
                .lastSuccess(failed.isEmpty() ? start : previous == null ? null : previous.getLastSuccess())
                .inSync(report.count(Outcome.IN_SYNC)).updated(report.count(Outcome.UPDATED))
                .ahead(report.count(Outcome.AHEAD)).notSelected(report.count(Outcome.NOT_SELECTED))
                .repacking(report.count(Outcome.REPACKING))
                .conflicts(report.of(Outcome.CONFLICT).stream()
                        .map(a -> PeerSyncState.Conflict.builder().albumId(a.albumId()).path(a.path())
                                .localHead(a.localHead()).remoteHead(a.remoteHead()).build())
                        .toList())
                .failures(failed.stream().limit(MAX_FAILURES_KEPT).map(a -> PeerSyncState.Failure.builder()
                        .albumId(a.albumId()).path(a.path()).message(shorten(a.message())).build()).toList())
                .build();
    }

    private PeerSyncState problem(final Peer peer, final PeerSyncState previous, final Instant start,
            final Problem problem) {
        final PeerSyncState.PeerSyncStateBuilder builder = previous == null
                ? PeerSyncState.builder().peerId(peer.getId())
                : previous.toBuilder();
        return builder.lastRun(start).problem(problem).build();
    }

    private static String shorten(final String message) {
        if (message == null)
            return "";
        return message.length() <= MAX_MESSAGE_LENGTH ? message : message.substring(0, MAX_MESSAGE_LENGTH);
    }

    private void publish(final Peer peer, final PeerSyncState state) {
        final String name = peer.getName();
        final Map<String, Integer> counts = Map.of("in-sync", state.getInSync(), "updated", state.getUpdated(), "ahead",
                state.getAhead(), "not-selected", state.getNotSelected(), "repacking",
                state.getRepacking() == null ? 0 : state.getRepacking(), "conflict",
                state.getConflicts() == null ? 0 : state.getConflicts().size(), "failed",
                state.getFailures() == null ? 0 : state.getFailures().size());
        counts.forEach((kind, value) -> albumGauges.computeIfAbsent(name + "/" + kind, key -> {
            final AtomicInteger gauge = new AtomicInteger();
            meterRegistry.gauge("raoa.sync.albums", Tags.of("peer", name, "state", kind), gauge);
            return gauge;
        }).set(value));
        if (state.getLastSuccess() != null)
            successGauges.computeIfAbsent(name, key -> {
                final AtomicLong gauge = new AtomicLong();
                meterRegistry.gauge("raoa.sync.last-success", Tags.of("peer", name), gauge);
                return gauge;
            }).set(state.getLastSuccess().getEpochSecond());
        if (state.getProblem() != null)
            Counter.builder("raoa.sync.problems").description("Runs that could not even start")
                    .tags("peer", name, "problem", state.getProblem().name()).register(meterRegistry).increment();
        if (state.getFailures() != null && !state.getFailures().isEmpty())
            Counter.builder("raoa.sync.failures").description("Albums that could not be fetched").tag("peer", name)
                    .register(meterRegistry).increment(state.getFailures().size());
    }
}

package ch.bergturbenthal.raoa.coordinator.service.impl.sync;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

import ch.bergturbenthal.raoa.coordinator.model.CoordinatorProperties;
import ch.bergturbenthal.raoa.elastic.model.PairingInvitation;
import ch.bergturbenthal.raoa.elastic.model.Peer;
import ch.bergturbenthal.raoa.elastic.model.PeerChange;
import ch.bergturbenthal.raoa.elastic.model.PeerSyncState;
import ch.bergturbenthal.raoa.elastic.model.User;
import ch.bergturbenthal.raoa.elastic.service.PeerService;
import ch.bergturbenthal.raoa.elastic.service.impl.PeerCipher;
import ch.bergturbenthal.raoa.libs.properties.Properties;
import ch.bergturbenthal.raoa.libs.service.impl.BareAlbumList;
import ch.bergturbenthal.raoa.libs.service.impl.ExecutorAsyncService;
import ch.bergturbenthal.raoa.libs.sync.AlbumHead;
import io.micrometer.core.instrument.simple.SimpleMeterRegistry;
import java.io.File;
import java.nio.file.Files;
import java.nio.file.Path;
import java.time.Clock;
import java.time.Duration;
import java.time.Instant;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.List;
import java.util.Map;
import java.util.Optional;
import java.util.UUID;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import org.eclipse.jgit.api.Git;
import org.eclipse.jgit.transport.RefSpec;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;
import reactor.core.publisher.Flux;
import reactor.core.publisher.Mono;

class PeerSyncServiceTest {
    /** The index of this instance, in memory. */
    static class MemoryPeers implements PeerService {
        final Map<UUID, Peer> peers = new ConcurrentHashMap<>();
        final Map<UUID, PeerSyncState> states = new ConcurrentHashMap<>();
        final Map<UUID, PeerChange> changes = new ConcurrentHashMap<>();

        @Override
        public Flux<Peer> listPeers() {
            return Flux.fromIterable(peers.values());
        }

        @Override
        public Mono<Peer> findPeer(final UUID id) {
            return Mono.justOrEmpty(peers.get(id));
        }

        @Override
        public Mono<Peer> save(final Peer peer) {
            peers.put(peer.getId(), peer);
            return Mono.just(peer);
        }

        @Override
        public Mono<Void> remove(final UUID id) {
            peers.remove(id);
            states.remove(id);
            return Mono.empty();
        }

        @Override
        public Mono<PeerSyncState> findSyncState(final UUID peerId) {
            return Mono.justOrEmpty(states.get(peerId));
        }

        @Override
        public Mono<PeerSyncState> saveSyncState(final PeerSyncState state) {
            states.put(state.getPeerId(), state);
            return Mono.just(state);
        }

        @Override
        public Mono<PeerChange> recordChange(final UUID peerId, final Instant time, final int albums,
                final boolean immediately) {
            final PeerChange asked = changes.get(peerId);
            final PeerChange change = PeerChange.builder().peerId(peerId).time(time).albums(albums)
                    .immediately(immediately || asked != null && asked.isImmediately()).build();
            changes.put(peerId, change);
            return Mono.just(change);
        }

        @Override
        public Flux<PeerChange> findChanges() {
            return Flux.fromIterable(changes.values());
        }

        @Override
        public Mono<Void> clearChange(final PeerChange handled) {
            // as the index does: only if the instance has not called again
            changes.remove(handled.getPeerId(), handled);
            return Mono.empty();
        }

        @Override
        public Mono<User> authenticate(final UUID peerId, final String token) {
            return Mono.empty();
        }

        @Override
        public Mono<PairingInvitation> saveInvitation(final PairingInvitation invitation) {
            return Mono.just(invitation);
        }

        @Override
        public Mono<Boolean> consumeInvitation(final String secret) {
            return Mono.just(false);
        }
    }

    private Path base;
    private Path localRoot;
    private ExecutorService executor;
    private BareAlbumList albumList;
    private final MemoryPeers peers = new MemoryPeers();
    private final PeerCipher cipher = new PeerCipher("test-secret");
    private final List<AlbumHead> offered = new ArrayList<>();
    private final Map<UUID, Path> remoteRepos = new ConcurrentHashMap<>();
    private PeerAlbumsClient.ProblemException clientProblem;
    private String seenUser;
    private String seenToken;
    private Duration minGap = Duration.ZERO;
    /** called when the other instance is asked for its albums (news can arrive then) */
    private Runnable whileAsking = () -> {
    };
    /** called before an album is fetched */
    private Runnable whileFetching = () -> {
    };
    private final List<List<UUID>> notices = new ArrayList<>();
    private final java.util.Set<UUID> notIndexed = ConcurrentHashMap.newKeySet();
    /** albums whose import is not packed yet */
    private final java.util.Set<UUID> heldBack = ConcurrentHashMap.newKeySet();
    private Peer peer;

    @BeforeEach
    void setUp() throws Exception {
        base = Files.createTempDirectory("peersync");
        localRoot = Files.createDirectory(base.resolve("local"));
        Git.init().setDirectory(localRoot.resolve(".meta.git").toFile()).setBare(true).call().close();
        final Properties properties = new Properties(localRoot.toFile(), new File(base.toFile(), "thumbnails"),
                new File(base.toFile(), "import"));
        executor = Executors.newFixedThreadPool(4);
        final SimpleMeterRegistry registry = new SimpleMeterRegistry();
        albumList = new BareAlbumList(properties, registry, new ExecutorAsyncService(executor, Optional.of(registry)));
        peer = Peer.builder().id(UUID.randomUUID()).name("mobil").baseUrl("https://other.example")
                .remoteId(UUID.randomUUID()).outboundToken(cipher.encrypt("the-token")).syncEnabled(true)
                .createdAt(Instant.now()).build();
        peers.save(peer).block();
    }

    @AfterEach
    void tearDown() throws Exception {
        executor.shutdownNow();
        executor.awaitTermination(10, java.util.concurrent.TimeUnit.SECONDS);
        try (var files = Files.walk(base)) {
            files.sorted(Comparator.reverseOrder()).map(Path::toFile).forEach(File::delete);
        }
    }

    private PeerSyncService service(final PeerCipher withCipher) {
        final CoordinatorProperties.Sync settings = new CoordinatorProperties.Sync();
        settings.setRetryPause(Duration.ZERO);
        settings.setAttempts(1);
        settings.setMinGap(minGap);
        final PeerAlbumsClient client = new PeerAlbumsClient() {
            @Override
            public List<AlbumHead> albums(final String baseUrl, final UUID id, final String token)
                    throws ProblemException {
                seenUser = id.toString();
                seenToken = token;
                whileAsking.run();
                if (clientProblem != null)
                    throw clientProblem;
                return List.copyOf(offered);
            }

            @Override
            public void notifyChange(final String baseUrl, final UUID id, final String token, final List<UUID> albums) {
                notices.add(albums);
            }
        };
        return new PeerSyncService(peers, withCipher, client, albumList, localRoot, settings, new SimpleMeterRegistry(),
                (baseUrl, id, token) -> (target, albumId, trackingRef) -> {
                    whileFetching.run();
                    try (Git git = new Git(target)) {
                        git.fetch().setRemote(remoteRepos.get(albumId).toString())
                                .setRefSpecs(new RefSpec("+refs/heads/master:" + trackingRef)).call();
                    } catch (org.eclipse.jgit.api.errors.GitAPIException e) {
                        throw new java.io.IOException(e);
                    }
                }, Clock.systemUTC());
    }

    private AlbumHead remoteAlbum(final String path) throws Exception {
        final UUID id = UUID.randomUUID();
        final Path dir = base.resolve("remote-" + id);
        try (Git git = Git.init().setDirectory(dir.toFile()).setInitialBranch("master").call()) {
            Files.writeString(dir.resolve("a.txt"), "a");
            // the id of an album is the one in its metadata file; the local list finds the album by it
            Files.writeString(dir.resolve(".raoa.json"), "{\"albumId\":\"" + id + "\"}");
            git.add().addFilepattern("a.txt").addFilepattern(".raoa.json").call();
            final var commit = git.commit().setMessage("a").setSign(false).setAuthor("t", "t@example.org")
                    .setCommitter("t", "t@example.org").call();
            remoteRepos.put(id, dir.resolve(".git"));
            final AlbumHead head = new AlbumHead(id, path, commit.name(), Instant.now());
            offered.add(head);
            return head;
        }
    }

    @Test
    void fetchesNewAlbumsAndStoresTheResult() throws Exception {
        remoteAlbum("2026/one");
        remoteAlbum("2026/two");

        final PeerSyncState state = service(cipher).sync(peer);

        assertEquals(2, state.getUpdated(), state.toString());
        assertNull(state.getProblem());
        assertNotNull(state.getLastSuccess());
        assertTrue(state.getConflicts().isEmpty());
        assertTrue(state.getFailures().isEmpty());
        assertTrue(Files.isDirectory(localRoot.resolve("2026/one.git")));
        assertEquals(peer.getRemoteId().toString(), seenUser, "logs in with the id that the other side knows");
        assertEquals("the-token", seenToken, "with the decrypted token");
        assertEquals(state, peers.states.get(peer.getId()));

        final PeerSyncState again = service(cipher).sync(peer);
        assertEquals(0, again.getUpdated());
        assertEquals(2, again.getInSync());
    }

    @Test
    void showsTheRunWhileItGoesOnAndRemovesItWithTheResult() throws Exception {
        remoteAlbum("2026/one");
        final PeerSyncService service = service(cipher);
        final List<PeerSyncState> seen = new ArrayList<>();
        whileAsking = () -> seen.add(peers.states.get(peer.getId()));
        whileFetching = () -> {
            service.tellRunning();
            seen.add(peers.states.get(peer.getId()));
        };

        final PeerSyncState result = service.sync(peer);

        assertEquals(2, seen.size(), seen.toString());
        final PeerSyncState asking = seen.get(0);
        assertNotNull(asking.getRunningSince(), "the start is written before the other instance is asked");
        assertNull(asking.getRunningTotal(), "nothing to count yet");
        assertTrue(asking.isAlive(Instant.now()));
        final PeerSyncState fetching = seen.get(1);
        assertEquals(asking.getRunningSince(), fetching.getRunningSince());
        assertNotNull(fetching.getRunningSeen());
        assertEquals(1, fetching.getRunningTotal(), "the new album");
        assertEquals(0, fetching.getRunningDone(), "told before it is fetched");
        assertNull(result.getRunningSince());
        assertNull(peers.states.get(peer.getId()).getRunningSince(), "the result has no run");
        assertEquals(1, result.getUpdated());

        // no run: the sign of life writes nothing
        peers.states.clear();
        service.tellRunning();
        assertTrue(peers.states.isEmpty());
    }

    @Test
    void aSecondRunWithTheSamePairingIsRefusedWhileTheFirstGoesOn() throws Exception {
        remoteAlbum("2026/one");
        final PeerSyncService service = service(cipher);
        final List<Throwable> refused = new ArrayList<>();
        whileAsking = () -> {
            try {
                service.sync(peer);
            } catch (IllegalStateException e) {
                refused.add(e);
            }
        };

        service.sync(peer);

        assertEquals(1, refused.size(), "the second run did not start");
        whileAsking = () -> {
        };
        assertEquals(1, service.sync(peer).getInSync(), "after the end of the first one a run starts again");
    }

    @Test
    void aRunOfADeadCoordinatorIsShownAsSuchAndGoneWithTheNextRun() throws Exception {
        final Instant old = Instant.now().minus(Duration.ofHours(2));
        final PeerSyncState left = PeerSyncState.builder().peerId(peer.getId()).lastRun(old).inSync(4).runningSince(old)
                .runningSeen(old.plusSeconds(60)).runningDone(1).runningTotal(5).build();
        peers.states.put(peer.getId(), left);
        assertTrue(!left.isAlive(Instant.now()), "no sign of life for more than three minutes");

        clientProblem = new PeerAlbumsClient.ProblemException(PeerSyncState.Problem.UNREACHABLE, "down", null);
        final PeerSyncState state = service(cipher).sync(peer);

        assertEquals(PeerSyncState.Problem.UNREACHABLE, state.getProblem());
        assertEquals(4, state.getInSync(), "the counts of the last run stay");
        assertNull(state.getRunningSince(), "the dead run is not carried over");
        assertNull(state.getRunningSeen());
    }

    @Test
    void reportsWhyTheOtherInstanceCannotBeReached() throws Exception {
        remoteAlbum("2026/one");
        service(cipher).sync(peer);

        clientProblem = new PeerAlbumsClient.ProblemException(PeerSyncState.Problem.REJECTED, "401", null);
        final PeerSyncState state = service(cipher).sync(peer);

        assertEquals(PeerSyncState.Problem.REJECTED, state.getProblem());
        assertEquals(1, peers.states.get(peer.getId()).getUpdated(), "the counts of the last good run stay");
        assertNotNull(state.getLastSuccess());

        clientProblem = null;
        assertNull(service(cipher).sync(peer).getProblem(), "the problem is gone with the next good run");
    }

    @Test
    void withoutTheKeyItSaysSoAndFetchesNothing() throws Exception {
        remoteAlbum("2026/one");

        final PeerSyncState state = service(new PeerCipher("")).sync(peer);

        assertEquals(PeerSyncState.Problem.NOT_CONFIGURED, state.getProblem());
        assertTrue(!Files.exists(localRoot.resolve("2026/one.git")));
    }

    @Test
    void onlyPairingsThatAreSwitchedOnAndNotPausedRun() throws Exception {
        remoteAlbum("2026/one");
        final Peer off = peer.toBuilder().id(UUID.randomUUID()).name("aus").syncEnabled(false).build();
        final Peer paused = peer.toBuilder().id(UUID.randomUUID()).name("pause").paused(true).build();
        peers.save(off).block();
        peers.save(paused).block();

        service(cipher).run();

        assertNotNull(peers.states.get(peer.getId()));
        assertNull(peers.states.get(off.getId()));
        assertNull(peers.states.get(paused.getId()));
    }

    @Test
    void remembersAConflictAndTheSelectionApplies() throws Exception {
        final AlbumHead first = remoteAlbum("2026/first");
        service(cipher).sync(peer);
        // both sides add a commit to the album
        final Path local = localRoot.resolve("2026/first.git");
        try (Git g = Git.cloneRepository().setURI(local.toString()).setDirectory(base.resolve("w").toFile()).call()) {
            Files.writeString(base.resolve("w/here.txt"), "h");
            g.add().addFilepattern("here.txt").call();
            g.commit().setMessage("here").setSign(false).setAuthor("t", "t@example.org")
                    .setCommitter("t", "t@example.org").call();
            g.push().setRemote("origin").add("master").call();
        }
        final Path remotePath = remoteRepos.get(first.id());
        try (Git g = Git.open(remotePath.getParent().toFile())) {
            Files.writeString(remotePath.getParent().resolve("there.txt"), "t");
            g.add().addFilepattern("there.txt").call();
            final var commit = g.commit().setMessage("there").setSign(false).setAuthor("t", "t@example.org")
                    .setCommitter("t", "t@example.org").call();
            offered.set(offered.indexOf(first), new AlbumHead(first.id(), first.path(), commit.name(), Instant.now()));
        }
        remoteAlbum("2026/second");
        remoteAlbum("2026/third");
        peers.save(peer = peer.toBuilder().newAlbumLimit(1).build()).block();

        final PeerSyncState state = service(cipher).sync(peer);

        assertEquals(1, state.getConflicts().size());
        assertEquals("2026/first", state.getConflicts().get(0).getPath());
        assertEquals(1, state.getUpdated(), "one of the two new albums fits the limit");
        assertEquals(1, state.getNotSelected());
        assertNotNull(state.getConflicts().get(0).getLocalHead());
        assertNotNull(state.getConflicts().get(0).getRemoteHead());
    }

    @Test
    void springKnowsWhichConstructorToUse() {
        // two constructors (one for the tests) and none marked: Spring fails at the start with "No default constructor"
        final long marked = java.util.Arrays.stream(PeerSyncService.class.getDeclaredConstructors())
                .filter(c -> c.isAnnotationPresent(org.springframework.beans.factory.annotation.Autowired.class))
                .count();
        assertEquals(1, marked);
    }

    @Test
    void newsStartsARunWithThatInstanceAndIsHandled() throws Exception {
        remoteAlbum("2026/one");
        peers.recordChange(peer.getId(), Instant.now(), 1, false).block();

        service(cipher).runChanged();

        assertEquals(1, peers.states.get(peer.getId()).getUpdated(), "fetched without waiting for the round");
        assertTrue(peers.changes.isEmpty(), "the news is handled");
    }

    @Test
    void newsOfAnInstanceThatIsNotFetchedFromIsDropped() throws Exception {
        remoteAlbum("2026/one");
        peers.save(peer.toBuilder().syncEnabled(false).build()).block();
        peers.recordChange(peer.getId(), Instant.now(), 1, false).block();

        service(cipher).runChanged();

        assertNull(peers.states.get(peer.getId()), "nothing was fetched");
        assertTrue(peers.changes.isEmpty());
    }

    @Test
    void newsThatArrivesDuringTheRunStaysForTheNextOne() throws Exception {
        remoteAlbum("2026/one");
        peers.recordChange(peer.getId(), Instant.parse("2026-12-23T10:00:00Z"), 1, false).block();
        // the other instance calls again while this one reads its albums: the run may have missed that commit
        whileAsking = () -> peers.recordChange(peer.getId(), Instant.parse("2026-12-23T10:00:05Z"), 1, false).block();

        service(cipher).runChanged();

        assertEquals(Instant.parse("2026-12-23T10:00:05Z"), peers.changes.get(peer.getId()).getTime());
    }

    @Test
    void newsWaitsForTheGapBetweenTwoRuns() throws Exception {
        minGap = Duration.ofHours(1);
        remoteAlbum("2026/one");
        final PeerSyncService service = service(cipher);
        peers.recordChange(peer.getId(), Instant.now(), 1, false).block();
        service.runChanged();
        final Instant first = peers.states.get(peer.getId()).getLastRun();

        peers.recordChange(peer.getId(), Instant.now().plusSeconds(1), 1, false).block();
        service.runChanged();

        assertEquals(first, peers.states.get(peer.getId()).getLastRun(), "no second run within the gap");
        assertEquals(1, peers.changes.size(), "the news stays until it can be handled");
    }

    @Test
    void aRunThatWasAskedForDoesNotWaitForTheGap() throws Exception {
        minGap = Duration.ofHours(1);
        remoteAlbum("2026/one");
        final PeerSyncService service = service(cipher);
        peers.recordChange(peer.getId(), Instant.now(), 1, false).block();
        service.runChanged();
        final Instant first = peers.states.get(peer.getId()).getLastRun();

        peers.recordChange(peer.getId(), Instant.now().plusSeconds(1), 0, true).block();
        // news from the other instance in the meantime does not take the request back
        peers.recordChange(peer.getId(), Instant.now().plusSeconds(2), 3, false).block();
        service.runChanged();

        assertTrue(peers.states.get(peer.getId()).getLastRun().isAfter(first), "ran again within the gap");
        assertTrue(peers.changes.isEmpty());
    }

    private PeerChangeNotifier notifier(final PeerSyncService service) {
        final CoordinatorProperties properties = new CoordinatorProperties();
        final PeerAlbumsClient client = new PeerAlbumsClient() {
            @Override
            public List<AlbumHead> albums(final String baseUrl, final UUID id, final String token) {
                return List.copyOf(offered);
            }

            @Override
            public void notifyChange(final String baseUrl, final UUID id, final String token, final List<UUID> albums) {
                notices.add(albums);
            }
        };
        // the index knows every album the test made, except the ones that the poller has "not read yet"
        return new PeerChangeNotifier(peers, cipher, client, albumList, service, properties, new SimpleMeterRegistry(),
                () -> {
                    final Map<UUID, Instant> index = new java.util.HashMap<>();
                    remoteRepos.keySet().stream().filter(id -> !notIndexed.contains(id))
                            .forEach(id -> index.put(id, null));
                    return index;
                }, heldBack::contains);
    }

    /** a new commit with the tree of the last one, as an import or a push makes it */
    private void localCommit(final String path) throws Exception {
        try (org.eclipse.jgit.lib.Repository repository = new org.eclipse.jgit.storage.file.FileRepositoryBuilder()
                .setGitDir(localRoot.resolve(path + ".git").toFile()).build();
                org.eclipse.jgit.lib.ObjectInserter inserter = repository.newObjectInserter()) {
            final org.eclipse.jgit.lib.ObjectId head = repository.resolve("refs/heads/master");
            final var commit = new org.eclipse.jgit.lib.CommitBuilder();
            commit.setTreeId(repository.resolve("refs/heads/master^{tree}"));
            commit.setParentId(head);
            final var who = new org.eclipse.jgit.lib.PersonIdent("t", "t@example.org");
            commit.setAuthor(who);
            commit.setCommitter(who);
            commit.setMessage("new state");
            final org.eclipse.jgit.lib.ObjectId id = inserter.insert(commit);
            inserter.flush();
            final var update = repository.updateRef("refs/heads/master");
            update.setNewObjectId(id);
            update.setForceUpdate(true);
            update.update();
        }
    }

    @Test
    void tellsTheOtherInstanceAboutANewStateOfAnAlbum() throws Exception {
        final AlbumHead one = remoteAlbum("2026/one");
        final PeerSyncService service = service(cipher);
        service.sync(peer);
        final PeerChangeNotifier notifier = notifier(service);
        assertEquals(0, notifier.notifyPeers(), "the first look is only the starting point");

        assertEquals(0, notifier.notifyPeers());
        assertTrue(notices.isEmpty(), "nothing changed");

        localCommit("2026/one");
        assertEquals(1, notifier.notifyPeers());

        assertEquals(List.of(List.of(one.id())), notices);
        assertEquals(0, notifier.notifyPeers(), "told once");
        assertEquals(1, notices.size());
    }

    @Test
    void anImportIsToldOnlyAfterItsRepack() throws Exception {
        final AlbumHead one = remoteAlbum("2026/one");
        final PeerSyncService service = service(cipher);
        service.sync(peer);
        final PeerChangeNotifier notifier = notifier(service);
        notifier.notifyPeers();

        heldBack.add(one.id());
        localCommit("2026/one");
        assertEquals(0, notifier.notifyPeers(), "the import is not packed yet");
        assertEquals(0, notifier.notifyPeers());
        assertTrue(notices.isEmpty());

        heldBack.remove(one.id());
        assertEquals(1, notifier.notifyPeers(), "packed: now it is news");
        assertEquals(List.of(List.of(one.id())), notices);
        assertEquals(0, notifier.notifyPeers(), "told once");
    }

    @Test
    void doesNotTellTheOtherInstanceWhatItGaveUsJustNow() throws Exception {
        final PeerSyncService service = service(cipher);
        final PeerChangeNotifier notifier = notifier(service);
        notifier.notifyPeers();
        remoteAlbum("2026/one");
        service.sync(peer);

        assertEquals(1, notifier.notifyPeers(), "a new album is news for this instance");

        assertTrue(notices.isEmpty(), "but not for the instance that it came from");
    }

    @Test
    void anAlbumIsNewsWhenItComesIntoTheIndexNotBefore() throws Exception {
        final AlbumHead one = remoteAlbum("2026/one");
        final PeerSyncService service = service(cipher);
        service.sync(peer);
        notIndexed.add(one.id());
        final PeerChangeNotifier notifier = notifier(service);
        notifier.notifyPeers();

        localCommit("2026/one");
        assertEquals(0, notifier.notifyPeers(), "not offered yet: the other instance would not get it");
        assertTrue(notices.isEmpty());

        // the poller has read it: from now on it is offered
        notIndexed.remove(one.id());
        assertEquals(1, notifier.notifyPeers());
        assertEquals(List.of(List.of(one.id())), notices);
        assertEquals(0, notifier.notifyPeers(), "told once");
    }

    @Test
    void doesNotTellAnyoneWhenNobodyIsPaired() throws Exception {
        peers.remove(peer.getId()).block();
        final PeerChangeNotifier notifier = notifier(service(cipher));
        assertEquals(0, notifier.notifyPeers());
        assertTrue(notices.isEmpty());
    }
}

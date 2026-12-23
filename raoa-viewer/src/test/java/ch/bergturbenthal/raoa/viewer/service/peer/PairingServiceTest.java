package ch.bergturbenthal.raoa.viewer.service.peer;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNotEquals;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import ch.bergturbenthal.raoa.elastic.model.PairingInvitation;
import ch.bergturbenthal.raoa.elastic.model.Peer;
import ch.bergturbenthal.raoa.elastic.model.PeerChange;
import ch.bergturbenthal.raoa.elastic.model.PeerSyncState;
import ch.bergturbenthal.raoa.elastic.model.User;
import ch.bergturbenthal.raoa.elastic.service.PeerService;
import ch.bergturbenthal.raoa.elastic.service.impl.PeerCipher;
import ch.bergturbenthal.raoa.viewer.service.peer.PairingException.Failure;
import java.time.Clock;
import java.time.Duration;
import java.time.Instant;
import java.time.ZoneOffset;
import java.util.Map;
import java.util.UUID;
import java.util.concurrent.ConcurrentHashMap;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;
import reactor.core.publisher.Flux;
import reactor.core.publisher.Mono;

class PairingServiceTest {
    /** The index of one instance, in memory. */
    static class MemoryPeers implements PeerService {
        final Map<UUID, Peer> peers = new ConcurrentHashMap<>();
        final Map<UUID, PeerSyncState> states = new ConcurrentHashMap<>();
        final Map<String, PairingInvitation> invitations = new ConcurrentHashMap<>();
        private final Clock clock;

        MemoryPeers(final Clock clock) {
            this.clock = clock;
        }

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
            return Mono.empty();
        }

        @Override
        public Flux<PeerChange> findChanges() {
            return Flux.empty();
        }

        @Override
        public Mono<Void> clearChange(final PeerChange handled) {
            return Mono.empty();
        }

        @Override
        public Mono<User> authenticate(final UUID peerId, final String token) {
            return findPeer(peerId).filter(p -> p.acceptsToken(token)).map(Peer::asUser);
        }

        @Override
        public Mono<PairingInvitation> saveInvitation(final PairingInvitation invitation) {
            invitations.put(invitation.getId(), invitation);
            return Mono.just(invitation);
        }

        @Override
        public Mono<Boolean> consumeInvitation(final String secret) {
            final PairingInvitation invitation = invitations.remove(Peer.hashToken(secret));
            return Mono.just(invitation != null && invitation.getValidUntil().isAfter(clock.instant()));
        }
    }

    static class MutableClock extends Clock {
        Instant now = Instant.parse("2026-12-23T10:00:00Z");

        @Override
        public ZoneOffset getZone() {
            return ZoneOffset.UTC;
        }

        @Override
        public Clock withZone(final java.time.ZoneId zone) {
            return this;
        }

        @Override
        public Instant instant() {
            return now;
        }
    }

    private final MutableClock clock = new MutableClock();
    private MemoryPeers centralPeers;
    private MemoryPeers mobilePeers;
    private PairingService central;
    private PairingService mobile;

    @BeforeEach
    void setUp() {
        centralPeers = new MemoryPeers(clock);
        mobilePeers = new MemoryPeers(clock);
        // the mobile instance reaches the central one directly, as through the network
        final PeerTransport toCentral = new PeerTransport() {
            @Override
            public Mono<RedeemResponse> redeem(final String baseUrl, final RedeemRequest request) {
                assertEquals("https://photos.example.org", baseUrl);
                return central.redeem(request);
            }

            @Override
            public Mono<Status> status(final String baseUrl, final UUID peerId, final String token) {
                return centralPeers.authenticate(peerId, token).map(user -> new Status(5))
                        .switchIfEmpty(Mono.error(new PairingException(Failure.REJECTED, "wrong login")));
            }
        };
        central = new PairingService(centralPeers, new PeerCipher("central key"), toCentral, clock);
        mobile = new PairingService(mobilePeers, new PeerCipher("mobile key"), toCentral, clock);
    }

    private String codeOfCentral() {
        return central.invite("https://photos.example.org/").block().code();
    }

    @Test
    void bothSidesGetAnAccessIntoTheOther() {
        final Peer onMobile = mobile.accept(codeOfCentral(), "https://mobile.example.org").block();
        final Peer onCentral = centralPeers.peers.values().iterator().next();

        assertEquals("photos.example.org", onMobile.getName());
        assertEquals("https://photos.example.org", onMobile.getBaseUrl());
        assertEquals("mobile.example.org", onCentral.getName());
        assertEquals("https://mobile.example.org", onCentral.getBaseUrl());
        // each knows the id with which the other one knows it
        assertEquals(onCentral.getId(), onMobile.getRemoteId());
        assertEquals(onMobile.getId(), onCentral.getRemoteId());
        assertEquals(1, mobilePeers.peers.size());
        assertEquals(1, centralPeers.peers.size());
    }

    @Test
    void theStoredTokensOpenTheOtherSideInBothDirections() {
        final Peer onMobile = mobile.accept(codeOfCentral(), "https://mobile.example.org").block();
        final Peer onCentral = centralPeers.peers.values().iterator().next();
        // the mobile instance reads the status of the central one with the token it stored
        assertEquals(5, mobile.status(onMobile).block().albums());
        // and the central instance logs in to the mobile one with the id and the token it stored
        final String tokenIntoMobile = new PeerCipher("central key").decrypt(onCentral.getOutboundToken());
        final User user = mobilePeers.authenticate(onCentral.getRemoteId(), tokenIntoMobile).block();
        assertEquals(onMobile.getId(), user.getId());
        assertTrue(user.isReadAll());
        assertEquals(null, mobilePeers.authenticate(onCentral.getRemoteId(), "wrong").block());
    }

    @Test
    void tokensAreNotStoredInClearText() {
        final Peer onMobile = mobile.accept(codeOfCentral(), "https://mobile.example.org").block();
        final Peer onCentral = centralPeers.peers.values().iterator().next();
        final String tokenIntoCentral = new PeerCipher("mobile key").decrypt(onMobile.getOutboundToken());
        assertTrue(onCentral.acceptsToken(tokenIntoCentral));
        assertNotEquals(tokenIntoCentral, onCentral.getInboundTokenHash());
        assertThrows(IllegalStateException.class,
                () -> new PeerCipher("other key").decrypt(onMobile.getOutboundToken()));
    }

    @Test
    void aCodeWorksOnce() {
        final String code = codeOfCentral();
        mobile.accept(code, "https://mobile.example.org").block();
        final PairingException second = assertThrows(PairingException.class,
                () -> mobile.accept(code, "https://mobile.example.org").block());
        assertEquals(Failure.REJECTED, second.getFailure());
        assertEquals(1, centralPeers.peers.size());
        assertEquals(1, mobilePeers.peers.size());
    }

    @Test
    void anExpiredCodeIsRefused() {
        final String code = codeOfCentral();
        clock.now = clock.now.plus(PairingService.INVITATION_VALIDITY).plusSeconds(1);
        final PairingException failure = assertThrows(PairingException.class,
                () -> mobile.accept(code, "https://mobile.example.org").block());
        assertEquals(Failure.REJECTED, failure.getFailure());
        assertTrue(mobilePeers.peers.isEmpty());
        assertTrue(centralPeers.peers.isEmpty());
    }

    @Test
    void aWrongSecretIsRefused() {
        final String code = codeOfCentral();
        final String forged = PairingServiceTestSupport.withSecret(code, "not-the-secret-not-the-secret-12345");
        final PairingException failure = assertThrows(PairingException.class,
                () -> mobile.accept(forged, "https://mobile.example.org").block());
        assertEquals(Failure.REJECTED, failure.getFailure());
        assertTrue(centralPeers.peers.isEmpty());
    }

    @Test
    void textThatIsNoCodeIsRefused() {
        for (final String text : new String[] { "", "hallo", "raoa-pair:", "raoa-pair:!!!", null })
            assertEquals(Failure.INVALID_CODE,
                    assertThrows(PairingException.class, () -> mobile.accept(text, "https://m.example.org").block())
                            .getFailure(),
                    String.valueOf(text));
    }

    @Test
    void addressesThatAreNoInstanceAreRefused() {
        for (final String url : new String[] { "ftp://x.example.org", "https://u:p@x.example.org",
                "https://x.example.org/pfad", "x.example.org", "https://x.example.org?a=b" })
            assertThrows(PairingException.class, () -> PairingService.normalizeBaseUrl(url), url);
        assertEquals("https://x.example.org", PairingService.normalizeBaseUrl(" https://x.example.org/ "));
        assertEquals("http://localhost:8090", PairingService.normalizeBaseUrl("http://localhost:8090"));
    }

    @Test
    void withoutSecretNothingIsPaired() {
        final PairingService unconfigured = new PairingService(centralPeers, new PeerCipher((String) null),
                new PeerTransport() {
                    @Override
                    public Mono<RedeemResponse> redeem(final String baseUrl, final RedeemRequest request) {
                        return Mono.empty();
                    }

                    @Override
                    public Mono<Status> status(final String baseUrl, final UUID peerId, final String token) {
                        return Mono.empty();
                    }
                }, clock);
        assertEquals(Failure.NOT_CONFIGURED,
                assertThrows(PairingException.class, () -> unconfigured.invite("https://x.example.org").block())
                        .getFailure());
        assertEquals(Failure.NOT_CONFIGURED, assertThrows(PairingException.class,
                () -> unconfigured.accept("raoa-pair:x", "https://x.example.org").block()).getFailure());
    }

    @Test
    void theCodeIsValidForFifteenMinutes() {
        final Instant before = clock.now;
        assertEquals(before.plus(Duration.ofMinutes(15)),
                central.invite("https://photos.example.org").block().validUntil());
    }
}

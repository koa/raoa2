package ch.bergturbenthal.raoa.viewer.interfaces.graphql;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

import ch.bergturbenthal.raoa.elastic.model.Peer;
import ch.bergturbenthal.raoa.elastic.model.PeerSyncState;
import ch.bergturbenthal.raoa.viewer.interfaces.graphql.PeerGraphql.PeerSyncResult;
import java.time.Instant;
import java.time.ZoneOffset;
import java.util.List;
import java.util.UUID;
import org.junit.jupiter.api.Test;

class PeerSyncResultTest {
    private final Peer peer = Peer.builder().id(UUID.randomUUID()).name("x").baseUrl("https://x.example")
            .syncEnabled(true).newAlbumLimit(20).newAlbumsSince(Instant.parse("2026-01-01T00:00:00Z")).build();

    @Test
    void aPairingThatNeverRanHasOnlyItsSettings() {
        final PeerSyncResult result = PeerSyncResult.of(peer, null);

        assertTrue(result.enabled());
        assertEquals(20, result.newAlbumLimit());
        assertEquals(Instant.parse("2026-01-01T00:00:00Z").atOffset(ZoneOffset.UTC), result.newAlbumsSince());
        assertNull(result.lastRun());
        assertEquals(0, result.inSync());
        assertTrue(result.conflicts().isEmpty());
    }

    @Test
    void takesTheCountsAndTheListsOfTheLastRun() {
        final UUID album = UUID.randomUUID();
        final PeerSyncState state = PeerSyncState.builder().peerId(peer.getId())
                .lastRun(Instant.parse("2026-12-23T10:00:00Z")).problem(PeerSyncState.Problem.UNREACHABLE).inSync(5)
                .updated(2).ahead(1).notSelected(7).conflicts(List.of(PeerSyncState.Conflict.builder().albumId(album)
                        .path("a/b").localHead("1").remoteHead("2").build()))
                .build();

        final PeerSyncResult result = PeerSyncResult.of(peer, state);

        assertEquals(PeerSyncState.Problem.UNREACHABLE, result.problem());
        assertEquals(5, result.inSync());
        assertEquals(7, result.notSelected());
        assertEquals("a/b", result.conflicts().get(0).getPath());
        assertTrue(result.failures().isEmpty(), "a state without failures reads as an empty list");
        assertNull(result.lastSuccess());
    }
}

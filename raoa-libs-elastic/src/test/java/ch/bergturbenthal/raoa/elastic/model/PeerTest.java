package ch.bergturbenthal.raoa.elastic.model;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNotEquals;
import static org.junit.jupiter.api.Assertions.assertTrue;

import com.fasterxml.jackson.databind.ObjectMapper;
import java.util.UUID;
import org.junit.jupiter.api.Test;

class PeerTest {
    private final Peer peer = Peer.builder().id(UUID.randomUUID()).name("mobil")
            .inboundTokenHash(Peer.hashToken("geheim")).build();

    @Test
    void acceptsOnlyItsOwnToken() {
        assertTrue(peer.acceptsToken("geheim"));
        assertFalse(peer.acceptsToken("Geheim"));
        assertFalse(peer.acceptsToken(""));
        assertFalse(peer.acceptsToken(null));
        // the stored value is not the token
        assertNotEquals("geheim", peer.getInboundTokenHash());
    }

    @Test
    void aPeerWithoutHashAcceptsNothing() {
        assertFalse(Peer.builder().id(UUID.randomUUID()).build().acceptsToken("geheim"));
    }

    @Test
    void tokensAreLongAndDiffer() {
        final String first = Peer.newToken();
        assertEquals(40, first.length());
        assertTrue(first.chars().allMatch(Character::isLetterOrDigit));
        assertNotEquals(first, Peer.newToken());
    }

    @Test
    void theIdentityMayReadEverythingAndAdministerNothing() {
        final User user = peer.asUser();
        assertEquals(peer.getId(), user.getId());
        assertTrue(user.isReadAll());
        assertFalse(user.isSuperuser());
        assertFalse(user.isEditor());
        // the download counters take the e-mail as a tag and refuse null
        assertEquals("peer:mobil", user.getUserData().getEmail());
    }

    @Test
    void readAllIsNotWrittenToTheUserFilesWhenFalse() throws Exception {
        final User normal = User.builder().id(UUID.randomUUID()).build();
        assertFalse(new ObjectMapper().writeValueAsString(normal).contains("readAll"));
        assertTrue(new ObjectMapper().writeValueAsString(peer.asUser()).contains("\"readAll\":true"));
    }
}

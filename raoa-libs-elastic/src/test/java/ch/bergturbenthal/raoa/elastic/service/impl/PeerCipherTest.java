package ch.bergturbenthal.raoa.elastic.service.impl;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNotEquals;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import org.junit.jupiter.api.Test;

class PeerCipherTest {
    @Test
    void decryptsWhatItEncrypted() {
        final PeerCipher cipher = new PeerCipher("ein geheimnis");
        final String stored = cipher.encrypt("token-123");
        assertNotEquals("token-123", stored);
        assertFalse(stored.contains("token-123"));
        assertEquals("token-123", cipher.decrypt(stored));
    }

    @Test
    void sameTextEncryptsDifferentEveryTime() {
        final PeerCipher cipher = new PeerCipher("ein geheimnis");
        assertNotEquals(cipher.encrypt("token"), cipher.encrypt("token"));
    }

    @Test
    void anotherKeyCannotRead() {
        final String stored = new PeerCipher("eins").encrypt("token");
        assertThrows(IllegalStateException.class, () -> new PeerCipher("zwei").decrypt(stored));
    }

    @Test
    void aChangedTextCannotBeRead() {
        final PeerCipher cipher = new PeerCipher("eins");
        final String stored = cipher.encrypt("token");
        final char last = stored.charAt(stored.length() - 5);
        final String changed = stored.substring(0, stored.length() - 5) + (last == 'A' ? 'B' : 'A')
                + stored.substring(stored.length() - 4);
        assertThrows(IllegalStateException.class, () -> cipher.decrypt(changed));
    }

    @Test
    void withoutSecretNothingWorks() {
        final PeerCipher cipher = new PeerCipher((String) null);
        assertFalse(cipher.isConfigured());
        assertThrows(IllegalStateException.class, () -> cipher.encrypt("token"));
        assertTrue(new PeerCipher("x").isConfigured());
    }
}

package ch.bergturbenthal.raoa.libs.service.impl;

import static org.junit.jupiter.api.Assertions.assertEquals;

import java.util.Optional;
import org.junit.jupiter.api.Test;

class FnchServiceTest {
    @Test
    void parsesTheEventId() {
        assertEquals(Optional.of(59047L), FnchService.parseEvent(" 59047 "));
        assertEquals(Optional.empty(), FnchService.parseEvent("abc"));
        assertEquals(Optional.empty(), FnchService.parseEvent(null));
    }
}

package ch.bergturbenthal.raoa.viewer.service.impl;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.time.Duration;
import java.time.Instant;
import java.util.Optional;
import org.junit.jupiter.api.Test;

class FnchServiceTest {
    private static final Instant NOW = Instant.parse("2026-12-22T12:00:00Z");

    @Test
    void parsesTheEventId() {
        assertEquals(Optional.of(59047L), FnchService.parseEvent(" 59047 "));
        assertEquals(Optional.empty(), FnchService.parseEvent("abc"));
        assertEquals(Optional.empty(), FnchService.parseEvent(null));
    }

    private static final Duration DAY = Duration.ofDays(1);
    private static final Duration STABLE = Duration.ofDays(14);

    @Test
    void asksWithoutStoredCopy() {
        assertTrue(FnchService.isDue(NOW, null, null, null, DAY, STABLE));
    }

    @Test
    void checksDailyWhileTheRidersStillChange() {
        final Instant changed = NOW.minus(Duration.ofDays(5));
        assertFalse(FnchService.isDue(NOW, changed, NOW.minus(Duration.ofHours(3)), null, DAY, STABLE));
        assertTrue(FnchService.isDue(NOW, changed, NOW.minus(Duration.ofHours(25)), null, DAY, STABLE));
        assertTrue(FnchService.isDue(NOW, changed, null, null, DAY, STABLE));
    }

    @Test
    void neverAsksAgainOnceTheRidersStayedTheSame() {
        assertFalse(FnchService.isDue(NOW, NOW.minus(Duration.ofDays(15)), null, null, DAY, STABLE));
    }

    @Test
    void leavesAFailingSourceAloneForAMinute() {
        assertFalse(FnchService.isDue(NOW, null, null, NOW.minusSeconds(30), DAY, STABLE));
        assertTrue(FnchService.isDue(NOW, null, null, NOW.minusSeconds(61), DAY, STABLE));
    }
}

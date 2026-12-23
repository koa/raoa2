package ch.bergturbenthal.raoa.libs.service.impl;

import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.time.Duration;
import java.time.Instant;
import java.util.Optional;
import org.junit.jupiter.api.Test;

class StoredResultsScheduleTest {
    private static final Instant NOW = Instant.parse("2026-12-22T12:00:00Z");
    private static final Optional<Duration> DAY = Optional.of(Duration.ofDays(1));
    private static final Duration STABLE = Duration.ofDays(14);

    private static boolean due(final Instant changedAt, final Instant lastCheck, final Instant lastFailure) {
        return AbstractStoredResults.isDue(NOW, DAY, changedAt, lastCheck, lastFailure, STABLE);
    }

    @Test
    void asksWithoutStoredCopyOnceAndThenOnlyAtTheInterval() {
        assertTrue(due(null, null, null));
        assertFalse(due(null, NOW.minus(Duration.ofHours(3)), null));
        assertTrue(due(null, NOW.minus(Duration.ofHours(25)), null));
    }

    @Test
    void checksDailyWhileTheDataStillChanges() {
        final Instant changed = NOW.minus(Duration.ofDays(5));
        assertFalse(due(changed, NOW.minus(Duration.ofHours(3)), null));
        assertTrue(due(changed, NOW.minus(Duration.ofHours(25)), null));
        assertTrue(due(changed, null, null));
    }

    @Test
    void neverAsksAgainOnceTheDataStayedTheSame() {
        assertFalse(due(NOW.minus(Duration.ofDays(15)), null, null));
    }

    @Test
    void leavesAFailingSourceAloneForAMinute() {
        assertFalse(due(null, null, NOW.minusSeconds(30)));
        assertTrue(due(null, null, NOW.minusSeconds(61)));
    }

    @Test
    void doesNotAskWhenTheScheduleSaysNotNow() {
        assertFalse(AbstractStoredResults.isDue(NOW, Optional.empty(), null, null, null, STABLE));
    }
}

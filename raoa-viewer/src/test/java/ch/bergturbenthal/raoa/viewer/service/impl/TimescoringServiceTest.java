package ch.bergturbenthal.raoa.viewer.service.impl;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.time.Duration;
import java.time.Instant;
import java.time.LocalDate;
import org.junit.jupiter.api.Test;

class TimescoringServiceTest {
    private static final TimescoringService.EventKey EVENT = TimescoringService
            .parseEvent("FRA/HARAS.20250917.20250921").orElseThrow();
    private static final Duration INTERVAL = Duration.ofMinutes(10);

    @Test
    void readsTheEventOfAPathOrAnAddress() {
        assertEquals(LocalDate.of(2025, 9, 17), EVENT.start());
        assertEquals(LocalDate.of(2025, 9, 21), EVENT.end());
        assertEquals("NED/OIRSCHOT.20230829.20230903", TimescoringService
                .parseEvent("https://results.menuitslagen.nl/NED/OIRSCHOT.20230829.20230903/").orElseThrow().path());
    }

    @Test
    void refusesAnythingElse() {
        assertTrue(TimescoringService.parseEvent(null).isEmpty());
        assertTrue(TimescoringService.parseEvent("").isEmpty());
        assertTrue(TimescoringService.parseEvent("FRA/../etc.20250917.20250921").isEmpty());
        assertTrue(TimescoringService.parseEvent("FRA/HARAS.20250917.20250921/../x").isEmpty());
        assertTrue(TimescoringService.parseEvent("FRA/HARAS.20251317.20250921").isEmpty());
    }

    @Test
    void readsOnceWithoutStoredCopy() {
        assertTrue(TimescoringService.isDue(Instant.parse("2030-01-01T00:00:00Z"), EVENT, null, INTERVAL));
    }

    @Test
    void asksOnlyAtIntervalsWhileTheEventRuns() {
        final Instant read = Instant.parse("2025-09-19T10:00:00Z");
        assertFalse(TimescoringService.isDue(Instant.parse("2025-09-19T10:05:00Z"), EVENT, read, INTERVAL));
        assertTrue(TimescoringService.isDue(Instant.parse("2025-09-19T10:10:00Z"), EVENT, read, INTERVAL));
    }

    @Test
    void doesNotAskBeforeTheEvent() {
        final Instant read = Instant.parse("2025-09-01T10:00:00Z");
        assertFalse(TimescoringService.isDue(Instant.parse("2025-09-10T10:00:00Z"), EVENT, read, INTERVAL));
        assertTrue(TimescoringService.isDue(Instant.parse("2025-09-16T10:00:00Z"), EVENT, read, INTERVAL));
    }

    @Test
    void readsOnceMoreAfterTheEventAndThenNeverAgain() {
        final Instant during = Instant.parse("2025-09-21T20:00:00Z");
        assertTrue(TimescoringService.isDue(Instant.parse("2025-09-24T10:00:00Z"), EVENT, during, INTERVAL));
        final Instant after = Instant.parse("2025-09-24T10:01:00Z");
        assertFalse(TimescoringService.isDue(Instant.parse("2026-12-16T10:00:00Z"), EVENT, after, INTERVAL));
    }
}

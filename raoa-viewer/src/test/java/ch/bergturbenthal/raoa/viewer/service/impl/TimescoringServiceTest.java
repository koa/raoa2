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
    void springCanCreateTheService() {
        // two constructors: without @Autowired the application does not start
        try (var context = new org.springframework.context.annotation.AnnotationConfigApplicationContext()) {
            context.registerBean(ch.bergturbenthal.raoa.viewer.properties.ViewerProperties.class);
            context.register(TimescoringService.class);
            context.refresh();
            assertTrue(context.getBean(TimescoringService.class) != null);
        }
    }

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
    void readsWithoutStoredCopyWheneverAskedButNotEveryMinute() {
        final Instant now = Instant.parse("2030-01-01T00:00:00Z");
        assertTrue(TimescoringService.isDue(now, EVENT, null, null, INTERVAL));
        assertFalse(TimescoringService.isDue(now, EVENT, null, now.minusSeconds(30), INTERVAL));
        assertTrue(TimescoringService.isDue(now, EVENT, null, now.minusSeconds(61), INTERVAL));
    }

    @Test
    void asksOnlyAtIntervalsWhileTheEventRuns() {
        final Instant stored = Instant.parse("2025-09-19T09:00:00Z");
        final Instant checked = Instant.parse("2025-09-19T10:00:00Z");
        assertFalse(TimescoringService.isDue(Instant.parse("2025-09-19T10:05:00Z"), EVENT, stored, checked, INTERVAL));
        assertTrue(TimescoringService.isDue(Instant.parse("2025-09-19T10:10:00Z"), EVENT, stored, checked, INTERVAL));
        // the first question after a restart
        assertTrue(TimescoringService.isDue(Instant.parse("2025-09-19T10:01:00Z"), EVENT, stored, null, INTERVAL));
    }

    @Test
    void doesNotAskBeforeTheEvent() {
        final Instant stored = Instant.parse("2025-09-01T10:00:00Z");
        assertFalse(TimescoringService.isDue(Instant.parse("2025-09-10T10:00:00Z"), EVENT, stored, null, INTERVAL));
        assertTrue(TimescoringService.isDue(Instant.parse("2025-09-16T10:00:00Z"), EVENT, stored, null, INTERVAL));
    }

    @Test
    void afterTheEventOncePerRunUnlessTheCopyWasChangedAfterwards() {
        final Instant during = Instant.parse("2025-09-21T20:00:00Z");
        final Instant now = Instant.parse("2026-12-16T10:00:00Z");
        assertTrue(TimescoringService.isDue(now, EVENT, during, null, INTERVAL));
        assertFalse(TimescoringService.isDue(now, EVENT, during, now.minusSeconds(5), INTERVAL));
        final Instant changedAfter = Instant.parse("2025-09-24T10:01:00Z");
        assertFalse(TimescoringService.isDue(now, EVENT, changedAfter, null, INTERVAL));
    }
}

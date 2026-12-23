package ch.bergturbenthal.raoa.libs.service.impl;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.time.Duration;
import java.time.Instant;
import java.time.LocalDate;
import java.util.Optional;
import org.junit.jupiter.api.Test;

class TimescoringServiceTest {
    private static final TimescoringService.EventKey EVENT = TimescoringService
            .parseEvent("FRA/HARAS.20250917.20250921").orElseThrow();
    private static final Duration INTERVAL = Duration.ofMinutes(10);

    @Test
    void springCanCreateTheService() {
        // two constructors: without @Autowired the application does not start
        try (var context = new org.springframework.context.annotation.AnnotationConfigApplicationContext()) {
            context.registerBean(ch.bergturbenthal.raoa.libs.properties.Properties.class);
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

    private static TimescoringService service() {
        return new TimescoringService(new ch.bergturbenthal.raoa.libs.properties.Properties());
    }

    @Test
    void asksEveryLiveIntervalWhileTheEventRunsAndDailyAfterwards() {
        final TimescoringService service = service();
        final String label = "FRA/HARAS.20250917.20250921";
        assertEquals(Optional.empty(), service.interval(label, Instant.parse("2025-09-10T10:00:00Z")));
        assertEquals(Optional.of(INTERVAL), service.interval(label, Instant.parse("2025-09-19T10:00:00Z")));
        assertEquals(Optional.of(Duration.ofDays(1)), service.interval(label, Instant.parse("2025-09-25T10:00:00Z")));
    }
}

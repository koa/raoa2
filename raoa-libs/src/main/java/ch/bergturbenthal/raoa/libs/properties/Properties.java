package ch.bergturbenthal.raoa.libs.properties;

import lombok.Data;
import lombok.NoArgsConstructor;
import lombok.RequiredArgsConstructor;
import lombok.extern.slf4j.Slf4j;
import org.springframework.boot.context.properties.ConfigurationProperties;
import org.springframework.lang.NonNull;
import org.springframework.validation.annotation.Validated;

import java.io.File;
import java.time.Duration;
import java.util.TimeZone;

@Slf4j
@ConfigurationProperties(prefix = "raoa")
@Data
// Two constructors: Spring Boot then binds through the setters. With only the constructor of the three @NonNull fields
// (which
// Lombok makes) it binds through the constructor and never sets the other fields from the configuration.
@NoArgsConstructor
@RequiredArgsConstructor
@Validated
public class Properties {
    @NonNull
    private File repository;
    @NonNull
    private File thumbnailDir;
    @NonNull
    private File importDir;
    private int maxConcurrent = 30;
    private int asyncThreadCount = 10;
    private String superuser = "107024483334418897627";
    private TimeZone timeZone = TimeZone.getDefault();
    /** Results of the driving competitions at menuitslagen.nl (timescoring), see TimescoringService. */
    private Timescoring timescoring = new Timescoring();
    /** Riders of the competitions of Swiss Equestrian, see FnchService. */
    private Fnch fnch = new Fnch();

    @Data
    public static class Timescoring {
        /** where the results are read from */
        private String baseUrl = "https://results.menuitslagen.nl";
        /** how often the source is asked while an event is running (day before the start to the day after the end) */
        private Duration liveInterval = Duration.ofMinutes(10);
        /** how often it is asked otherwise, as long as the results are not final */
        private Duration refreshInterval = Duration.ofDays(1);
        /** the results are final when they did not change for this long (they are completed days after the event) */
        private Duration stablePeriod = Duration.ofDays(14);
    }

    @Data
    public static class Fnch {
        /** where the riders are read from */
        private String baseUrl = "https://info.swiss-equestrian.ch";
        /** how often the source is asked as long as the riders are not final */
        private Duration refreshInterval = Duration.ofDays(1);
        /** the riders are final when they did not change for this long */
        private Duration stablePeriod = Duration.ofDays(14);
        /** pause before every request to the source (it answers too many requests with 429) */
        private Duration requestPause = Duration.ofMillis(500);
    }
}

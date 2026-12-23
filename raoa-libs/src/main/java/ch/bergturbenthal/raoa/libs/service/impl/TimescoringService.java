package ch.bergturbenthal.raoa.libs.service.impl;

import ch.bergturbenthal.raoa.libs.properties.Properties;
import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.node.ObjectNode;
import java.time.Clock;
import java.time.Duration;
import java.time.Instant;
import java.time.LocalDate;
import java.time.ZoneOffset;
import java.time.format.DateTimeFormatter;
import java.util.List;
import java.util.Map;
import java.util.Optional;
import java.util.concurrent.ConcurrentHashMap;
import java.util.regex.Matcher;
import java.util.regex.Pattern;
import org.springframework.beans.factory.annotation.Autowired;
import org.springframework.http.HttpStatusCode;
import org.springframework.stereotype.Service;
import org.springframework.web.reactive.function.client.ExchangeStrategies;
import org.springframework.web.reactive.function.client.WebClient;
import reactor.core.publisher.Mono;

/**
 * Results of driving competitions published by timescoring (results.menuitslagen.nl).
 * <p>
 * An album names its event in the label {@value #LABEL} (<code>FRA/HARAS.20250917.20250921</code>). The results of the
 * event (the files Dressage, Marathon and Cones) are kept in the album itself, in the hidden file {@value #FILENAME}.
 * The coordinator keeps it up to date (see {@link AbstractStoredResults}): every live interval while the event runs
 * (from the day before the start to the day after the end), otherwise every refresh interval until the results stayed
 * the same for the stable period; before the event nothing is asked.
 */
@Service
public class TimescoringService extends AbstractStoredResults {
    public static final String LABEL = "timescoring-event";
    public static final String FILENAME = ".timescoring.json";
    static final List<String> PARTS = List.of("Dressage", "Marathon", "Cones");
    private static final Pattern EVENT = Pattern.compile("(?:^|/)([A-Z]{3}/[A-Za-z0-9_-]+\\.(\\d{8})\\.(\\d{8}))/?$");
    private static final DateTimeFormatter DAY = DateTimeFormatter.BASIC_ISO_DATE;

    /** path below the base address and the first and last day of the event */
    record EventKey(String path, LocalDate start, LocalDate end) {
    }

    /** a source that does not answer must not hold the album */
    private static final Duration REQUEST_TIMEOUT = Duration.ofSeconds(20);
    private final WebClient client;
    private final Duration liveInterval;
    private final Duration refreshInterval;
    /**
     * the update stamps seen last per event and part: a stamp that moved without a change of the data is not fetched
     * again
     */
    private final Map<String, String> stamps = new ConcurrentHashMap<>();

    @Autowired
    public TimescoringService(final Properties properties) {
        this(properties, Clock.systemUTC());
    }

    TimescoringService(final Properties properties, final Clock clock) {
        super(properties.getTimescoring().getStablePeriod(), clock);
        final Properties.Timescoring config = properties.getTimescoring();
        this.client = WebClient.builder().baseUrl(config.getBaseUrl()).exchangeStrategies(
                ExchangeStrategies.builder().codecs(c -> c.defaultCodecs().maxInMemorySize(32 * 1024 * 1024)).build())
                .build();
        this.liveInterval = config.getLiveInterval();
        this.refreshInterval = config.getRefreshInterval();
    }

    /** The event of a label value: the path or an address of the results page. Anything else is refused. */
    static Optional<EventKey> parseEvent(final String label) {
        if (label == null)
            return Optional.empty();
        final Matcher matcher = EVENT.matcher(label.trim());
        if (!matcher.find())
            return Optional.empty();
        try {
            return Optional.of(new EventKey(matcher.group(1), LocalDate.parse(matcher.group(2), DAY),
                    LocalDate.parse(matcher.group(3), DAY)));
        } catch (RuntimeException e) {
            return Optional.empty();
        }
    }

    @Override
    public String name() {
        return "timescoring results";
    }

    @Override
    protected String label() {
        return LABEL;
    }

    @Override
    protected String filename() {
        return FILENAME;
    }

    @Override
    protected boolean usable(final String labelValue) {
        return parseEvent(labelValue).isPresent();
    }

    @Override
    protected Optional<Duration> interval(final String labelValue, final Instant now) {
        final EventKey event = parseEvent(labelValue).orElseThrow();
        final Instant liveFrom = event.start().minusDays(1).atStartOfDay().toInstant(ZoneOffset.UTC);
        final Instant liveUntil = event.end().plusDays(2).atStartOfDay().toInstant(ZoneOffset.UTC);
        if (now.isBefore(liveFrom))
            return Optional.empty();
        return Optional.of(now.isBefore(liveUntil) ? liveInterval : refreshInterval);
    }

    @Override
    protected boolean sameContent(final JsonNode stored, final JsonNode fresh) {
        return fresh.get("parts").equals(stored.get("parts"));
    }

    @Override
    protected Mono<ObjectNode> fetch(final String labelValue, final JsonNode stored) {
        return fetch(parseEvent(labelValue).orElseThrow(), stored);
    }

    /** Asks the source for every part; a part that did not change (same update stamp) is taken from the stored copy. */
    private Mono<ObjectNode> fetch(final EventKey event, final JsonNode stored) {
        return reactor.core.publisher.Flux.fromIterable(PARTS).concatMap(part -> fetchPart(event, part, stored))
                .collectList().map(results -> {
                    final ObjectNode root = mapper.createObjectNode();
                    root.put("event", event.path());
                    final ObjectNode updates = root.putObject("updates");
                    final ObjectNode parts = root.putObject("parts");
                    for (final PartResult result : results) {
                        if (result.data() != null) {
                            parts.set(result.part(), result.data());
                            if (!result.stamp().isEmpty())
                                updates.put(result.part(), result.stamp());
                        }
                    }
                    if (parts.isEmpty())
                        throw new IllegalStateException("No results found for " + event.path());
                    return root;
                });
    }

    private record PartResult(String part, String stamp, JsonNode data) {
    }

    private Mono<PartResult> fetchPart(final EventKey event, final String part, final JsonNode stored) {
        final String base = "/" + event.path() + "/JSON/" + part + ".json";
        final String storedStamp = Optional.ofNullable(stamps.get(event.path() + "/" + part))
                .orElse(stored == null ? null : stored.path("updates").path(part).asText(null));
        final JsonNode storedData = stored == null ? null : stored.path("parts").get(part);
        return client.get().uri(base + "_update").retrieve().bodyToMono(String.class).timeout(REQUEST_TIMEOUT)
                .map(String::trim).onErrorResume(ex -> Mono.just("")).flatMap(stamp -> {
                    if (!stamp.isEmpty())
                        stamps.put(event.path() + "/" + part, stamp);
                    if (!stamp.isEmpty() && stamp.equals(storedStamp) && storedData != null)
                        return Mono.just(new PartResult(part, stamp, storedData));
                    return client.get().uri(base).exchangeToMono(response -> {
                        final HttpStatusCode status = response.statusCode();
                        if (status.value() == 404) {
                            // a part that is gone from the source stays as it was stored
                            return Mono.just(new PartResult(part, "", storedData));
                        }
                        if (!status.is2xxSuccessful())
                            return response.createException().flatMap(Mono::error);
                        return response.bodyToMono(byte[].class).map(body -> new PartResult(part, stamp, parse(body)));
                    }).timeout(REQUEST_TIMEOUT);
                });
    }
}

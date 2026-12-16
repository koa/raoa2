package ch.bergturbenthal.raoa.viewer.service.impl;

import ch.bergturbenthal.raoa.libs.model.AlbumMeta;
import ch.bergturbenthal.raoa.libs.service.GitAccess;
import ch.bergturbenthal.raoa.libs.service.Updater;
import ch.bergturbenthal.raoa.viewer.properties.ViewerProperties;
import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.fasterxml.jackson.databind.node.ObjectNode;
import java.io.File;
import java.io.IOException;
import java.nio.file.Files;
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
import lombok.extern.slf4j.Slf4j;
import org.eclipse.jgit.lib.ObjectLoader;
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
 * event (the files Dressage, Marathon and Cones) are kept in the album itself, in the hidden file {@value #FILENAME},
 * so the live source is only asked while the event runs. It is asked only when somebody asks for the results, and the
 * album is written only when the results changed (see {@link #isDue}). An album without a stored copy reads the source
 * whenever it is asked for, however late.
 */
@Slf4j
@Service
public class TimescoringService {
    public static final String LABEL = "timescoring-event";
    public static final String FILENAME = ".timescoring.json";
    static final List<String> PARTS = List.of("Dressage", "Marathon", "Cones");
    private static final Pattern EVENT = Pattern.compile("(?:^|/)([A-Z]{3}/[A-Za-z0-9_-]+\\.(\\d{8})\\.(\\d{8}))/?$");
    private static final DateTimeFormatter DAY = DateTimeFormatter.BASIC_ISO_DATE;

    /** path below the base address and the first and last day of the event */
    record EventKey(String path, LocalDate start, LocalDate end) {
    }

    /** a source that does not answer must not hold the album (the running read is shared by all its clients) */
    private static final Duration REQUEST_TIMEOUT = Duration.ofSeconds(20);
    private final ObjectMapper mapper = new ObjectMapper();
    private final WebClient client;
    private final Duration refreshInterval;
    private final Clock clock;
    private final Map<String, Mono<String>> running = new ConcurrentHashMap<>();
    private final Map<String, Instant> lastCheck = new ConcurrentHashMap<>();
    /**
     * the update stamps seen last per event and part: a stamp that moved without a change of the data is not fetched
     * again
     */
    private final Map<String, String> stamps = new ConcurrentHashMap<>();

    @Autowired
    public TimescoringService(final ViewerProperties properties) {
        this(properties, Clock.systemUTC());
    }

    TimescoringService(final ViewerProperties properties, final Clock clock) {
        final ViewerProperties.Timescoring config = properties.getTimescoring();
        this.client = WebClient.builder().baseUrl(config.getBaseUrl()).exchangeStrategies(
                ExchangeStrategies.builder().codecs(c -> c.defaultCodecs().maxInMemorySize(32 * 1024 * 1024)).build())
                .build();
        this.refreshInterval = config.getRefreshInterval();
        this.clock = clock;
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

    /** how long a source without usable results is left alone before it is asked again (nothing stored yet) */
    static final Duration RETRY_WITHOUT_RESULTS = Duration.ofMinutes(1);

    /**
     * Whether the source has to be asked now (only called when somebody asks for the results).
     * <ul>
     * <li>Nothing stored yet: always, whenever it is asked for, but not more often than every minute.</li>
     * <li>While the event runs (from the day before the start until the end of the day after the end): every refresh
     * interval.</li>
     * <li>After that: once per run of the server, and only as long as the stored copy was not changed after the
     * event.</li>
     * <li>Before the event: never.</li>
     * </ul>
     *
     * @param storedChange
     *            when the stored copy was written (the last change), null if there is none
     * @param lastCheck
     *            when this server last asked the source for this event, null if it did not yet
     */
    static boolean isDue(final Instant now, final EventKey event, final Instant storedChange, final Instant lastCheck,
            final Duration interval) {
        if (storedChange == null)
            return lastCheck == null || Duration.between(lastCheck, now).compareTo(RETRY_WITHOUT_RESULTS) >= 0;
        final Instant liveFrom = event.start().minusDays(1).atStartOfDay().toInstant(ZoneOffset.UTC);
        final Instant liveUntil = event.end().plusDays(2).atStartOfDay().toInstant(ZoneOffset.UTC);
        if (now.isBefore(liveFrom))
            return false;
        if (now.isBefore(liveUntil))
            return lastCheck == null || Duration.between(lastCheck, now).compareTo(interval) >= 0;
        return lastCheck == null && storedChange.isBefore(liveUntil);
    }

    /** The stored results of the album as JSON text, refreshed when due; empty if the album has no event. */
    public Mono<String> load(final GitAccess album) {
        return album.getMetadata().map(AlbumMeta::getLabels).flatMap(labels -> {
            final Optional<EventKey> event = parseEvent(labels == null ? null : labels.get(LABEL));
            if (event.isEmpty())
                return Mono.<String> empty();
            return album.getFullPath().flatMap(key -> running.computeIfAbsent(key,
                    k -> refresh(album, event.get(), k).doFinally(s -> running.remove(k)).cache()));
        });
    }

    /**
     * @param albumKey
     *            identifies the album: its question to the source is counted on its own, albums of one event differ
     */
    private Mono<String> refresh(final GitAccess album, final EventKey event, final String albumKey) {
        return album.readObject(FILENAME).map(ObjectLoader::getBytes).map(this::parse).map(Optional::of)
                .onErrorResume(ex -> {
                    log.warn("Ignore the unreadable {} of {}", FILENAME, event.path(), ex);
                    return Mono.empty();
                }).defaultIfEmpty(Optional.empty()).flatMap(stored -> {
                    final Instant now = clock.instant();
                    final Instant storedChange = stored
                            .map(d -> Instant.parse(d.path("fetchedAt").asText("1970-01-01T00:00:00Z"))).orElse(null);
                    final Mono<String> storedText = Mono.justOrEmpty(stored.map(JsonNode::toString));
                    if (!isDue(now, event, storedChange, lastCheck.get(albumKey), refreshInterval))
                        return storedText;
                    lastCheck.put(albumKey, now);
                    return fetch(event, stored.orElse(null)).flatMap(fresh -> {
                        // only a change of the results is written, a read without news leaves the album alone
                        if (stored.isPresent() && fresh.get("parts").equals(stored.get().get("parts")))
                            return storedText;
                        return store(album, fresh).thenReturn(fresh.toString());
                    }).onErrorResume(ex -> {
                        log.warn("Cannot read the results of {}: {}", event.path(), ex.toString());
                        return storedText;
                    });
                });
    }

    private JsonNode parse(final byte[] bytes) {
        try {
            return mapper.readTree(bytes);
        } catch (IOException e) {
            throw new IllegalStateException("Cannot read " + FILENAME, e);
        }
    }

    /** Asks the source for every part; a part that did not change (same update stamp) is taken from the stored copy. */
    private Mono<ObjectNode> fetch(final EventKey event, final JsonNode stored) {
        return reactor.core.publisher.Flux.fromIterable(PARTS).concatMap(part -> fetchPart(event, part, stored))
                .collectList().map(results -> {
                    final ObjectNode root = mapper.createObjectNode();
                    root.put("event", event.path());
                    root.put("fetchedAt", clock.instant().toString());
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

    private Mono<Boolean> store(final GitAccess album, final ObjectNode document) {
        try {
            final File tempFile = File.createTempFile("timescoring", ".json");
            Files.write(tempFile.toPath(), mapper.writeValueAsBytes(document));
            final Updater.CommitContext context = Updater.CommitContext.builder().message("update timescoring results")
                    .username("raoa").build();
            return album.createUpdater().flatMap(updater -> updater.importFile(tempFile.toPath(), FILENAME, true)
                    .flatMap(id -> updater.commit(context))).doFinally(signal -> tempFile.delete());
        } catch (IOException e) {
            return Mono.error(e);
        }
    }
}

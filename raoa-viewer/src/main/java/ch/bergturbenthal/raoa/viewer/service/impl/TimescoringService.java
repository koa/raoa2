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
 * so the live source is only asked while the event runs: from the day before the start to the day after the end, at
 * most every <code>refresh-interval</code>. Once a read after that period is stored, the stored copy is final and never
 * refreshed. An album without a stored copy reads the source once, whatever the date.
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

    private final ObjectMapper mapper = new ObjectMapper();
    private final WebClient client;
    private final Duration refreshInterval;
    private final Clock clock;
    private final Map<String, Mono<String>> running = new ConcurrentHashMap<>();
    private final Map<String, Instant> lastCheck = new ConcurrentHashMap<>();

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

    /**
     * Whether the source has to be asked. Live from the day before the start until the end of the day after the end:
     * every refresh interval. After that once more, unless the stored copy was already read after that time.
     */
    static boolean isDue(final Instant now, final EventKey event, final Instant lastRead, final Duration interval) {
        if (lastRead == null)
            return true;
        final Instant liveFrom = event.start().minusDays(1).atStartOfDay().toInstant(ZoneOffset.UTC);
        final Instant liveUntil = event.end().plusDays(2).atStartOfDay().toInstant(ZoneOffset.UTC);
        if (!lastRead.isBefore(liveUntil))
            return false;
        if (now.isBefore(liveFrom))
            return false;
        if (!now.isBefore(liveUntil))
            return true;
        return Duration.between(lastRead, now).compareTo(interval) >= 0;
    }

    /** The stored results of the album as JSON text, refreshed when due; empty if the album has no event. */
    public Mono<String> load(final GitAccess album) {
        return album.getMetadata().map(AlbumMeta::getLabels).flatMap(labels -> {
            final Optional<EventKey> event = parseEvent(labels == null ? null : labels.get(LABEL));
            if (event.isEmpty())
                return Mono.<String> empty();
            return album.getFullPath().flatMap(key -> running.computeIfAbsent(key,
                    k -> refresh(album, event.get()).doFinally(s -> running.remove(k)).cache()));
        });
    }

    private Mono<String> refresh(final GitAccess album, final EventKey event) {
        return album.readObject(FILENAME).map(ObjectLoader::getBytes).map(this::parse).map(Optional::of)
                .defaultIfEmpty(Optional.empty()).flatMap(stored -> {
                    final Instant now = clock.instant();
                    final Instant lastRead = stored
                            .map(d -> Instant.parse(d.path("fetchedAt").asText("1970-01-01T00:00:00Z")))
                            .map(i -> latest(i, lastCheck.get(event.path()))).orElse(null);
                    if (!isDue(now, event, lastRead, refreshInterval))
                        return Mono.just(stored.map(JsonNode::toString).orElse(""));
                    lastCheck.put(event.path(), now);
                    return fetch(event, stored.orElse(null)).flatMap(fresh -> {
                        final boolean changed = stored.isEmpty()
                                || !fresh.get("parts").equals(stored.get().get("parts"))
                                || becomesFinal(event, now, stored.get());
                        if (!changed)
                            return Mono.just(stored.get().toString());
                        return store(album, fresh).thenReturn(fresh.toString());
                    }).onErrorResume(ex -> {
                        log.warn("Cannot read the results of {}", event.path(), ex);
                        return Mono.just(stored.map(JsonNode::toString).orElse(""));
                    });
                }).filter(s -> !s.isEmpty());
    }

    private static Instant latest(final Instant a, final Instant b) {
        return b != null && b.isAfter(a) ? b : a;
    }

    /** The first read after the event: the copy is stored once more, so it counts as final. */
    private static boolean becomesFinal(final EventKey event, final Instant now, final JsonNode stored) {
        final Instant liveUntil = event.end().plusDays(2).atStartOfDay().toInstant(ZoneOffset.UTC);
        return !now.isBefore(liveUntil)
                && Instant.parse(stored.path("fetchedAt").asText("1970-01-01T00:00:00Z")).isBefore(liveUntil);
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
        final String storedStamp = stored == null ? null : stored.path("updates").path(part).asText(null);
        final JsonNode storedData = stored == null ? null : stored.path("parts").get(part);
        return client.get().uri(base + "_update").retrieve().bodyToMono(String.class).map(String::trim)
                .onErrorResume(ex -> Mono.just("")).flatMap(stamp -> {
                    if (!stamp.isEmpty() && stamp.equals(storedStamp) && storedData != null)
                        return Mono.just(new PartResult(part, stamp, storedData));
                    return client.get().uri(base).exchangeToMono(response -> {
                        final HttpStatusCode status = response.statusCode();
                        if (status.value() == 404)
                            return Mono.just(new PartResult(part, "", null));
                        if (!status.is2xxSuccessful())
                            return response.createException().flatMap(Mono::error);
                        return response.bodyToMono(byte[].class).map(body -> new PartResult(part, stamp, parse(body)));
                    });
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

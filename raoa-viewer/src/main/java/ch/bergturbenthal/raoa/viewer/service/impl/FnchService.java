package ch.bergturbenthal.raoa.viewer.service.impl;

import ch.bergturbenthal.raoa.libs.model.AlbumMeta;
import ch.bergturbenthal.raoa.libs.service.GitAccess;
import ch.bergturbenthal.raoa.libs.service.Updater;
import ch.bergturbenthal.raoa.viewer.properties.ViewerProperties;
import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.fasterxml.jackson.databind.node.ArrayNode;
import com.fasterxml.jackson.databind.node.ObjectNode;
import java.io.File;
import java.io.IOException;
import java.nio.file.Files;
import java.time.Clock;
import java.time.Duration;
import java.time.Instant;
import java.util.Map;
import java.util.Optional;
import java.util.TreeSet;
import java.util.concurrent.ConcurrentHashMap;
import lombok.extern.slf4j.Slf4j;
import org.eclipse.jgit.lib.ObjectLoader;
import org.springframework.beans.factory.annotation.Autowired;
import org.springframework.stereotype.Service;
import org.springframework.web.reactive.function.client.WebClient;
import reactor.core.publisher.Flux;
import reactor.core.publisher.Mono;

/**
 * The riders of a competition of Swiss Equestrian (info.swiss-equestrian.ch).
 * <p>
 * An album names its event in the label {@value #LABEL}. The ids of the riders (all classes of the event) are kept in
 * the album itself, in the hidden file {@value #FILENAME}, so a group that is created later can be linked to the
 * participants without asking the source again. The source is asked only when nothing is stored yet or the stored copy
 * was not stable yet (see {@link #isDue}), one request after the other with a pause (the source answers too many
 * requests with 429); a failed read leaves the stored copy as it is.
 */
@Slf4j
@Service
public class FnchService {
    public static final String LABEL = "fnch-competition-id";
    public static final String FILENAME = ".fnch.json";
    private static final Duration REQUEST_TIMEOUT = Duration.ofSeconds(20);
    /** how long a source that failed is left alone */
    static final Duration RETRY_AFTER_FAILURE = Duration.ofMinutes(1);
    private final ObjectMapper mapper = new ObjectMapper();
    private final WebClient client;
    private final Duration refreshInterval;
    private final Duration stablePeriod;
    private final Duration pause;
    private final Clock clock;
    private final Map<String, Mono<String>> running = new ConcurrentHashMap<>();
    private final Map<String, Instant> lastCheck = new ConcurrentHashMap<>();
    private final Map<String, Instant> lastFailure = new ConcurrentHashMap<>();

    @Autowired
    public FnchService(final ViewerProperties properties) {
        this(properties, Clock.systemUTC());
    }

    FnchService(final ViewerProperties properties, final Clock clock) {
        final ViewerProperties.Fnch config = properties.getFnch();
        this.client = WebClient.builder().baseUrl(config.getBaseUrl()).build();
        this.refreshInterval = config.getRefreshInterval();
        this.stablePeriod = config.getStablePeriod();
        this.pause = config.getRequestPause();
        this.clock = clock;
    }

    /** The id of the event in a label value, empty if it is not a number. */
    static Optional<Long> parseEvent(final String label) {
        if (label == null)
            return Optional.empty();
        try {
            return Optional.of(Long.parseLong(label.trim()));
        } catch (NumberFormatException e) {
            return Optional.empty();
        }
    }

    /**
     * Whether the source has to be asked. The riders are final only some days after the event, so a copy is checked
     * again every refresh interval (per run of the server) as long as the riders changed within the stable period; the
     * copy is final once they stayed the same that long.
     *
     * @param changedAt
     *            when the riders of the stored copy last changed, null if nothing is stored
     */
    static boolean isDue(final Instant now, final Instant changedAt, final Instant lastCheck, final Instant lastFailure,
            final Duration interval, final Duration stable) {
        if (lastFailure != null && Duration.between(lastFailure, now).compareTo(RETRY_AFTER_FAILURE) < 0)
            return false;
        if (changedAt == null)
            return true;
        if (Duration.between(changedAt, now).compareTo(stable) >= 0)
            return false;
        return lastCheck == null || Duration.between(lastCheck, now).compareTo(interval) >= 0;
    }

    /** The stored riders of the album as JSON text, read when due; empty if the album has no event. */
    public Mono<String> load(final GitAccess album) {
        return album.getMetadata().map(AlbumMeta::getLabels).flatMap(labels -> {
            final Optional<Long> event = parseEvent(labels == null ? null : labels.get(LABEL));
            if (event.isEmpty())
                return Mono.<String> empty();
            return album.getFullPath().flatMap(key -> running.computeIfAbsent(key,
                    k -> refresh(album, event.get(), k).doFinally(s -> running.remove(k)).cache()));
        });
    }

    private Mono<String> refresh(final GitAccess album, final long event, final String albumKey) {
        return album.readObject(FILENAME).map(ObjectLoader::getBytes).map(this::parse).map(Optional::of)
                .onErrorResume(ex -> {
                    log.warn("Ignore the unreadable {} of event {}", FILENAME, event, ex);
                    return Mono.empty();
                }).defaultIfEmpty(Optional.empty()).flatMap(stored -> {
                    final Instant now = clock.instant();
                    final Instant storedChange = stored
                            .map(d -> Instant.parse(d.path("fetchedAt").asText("1970-01-01T00:00:00Z"))).orElse(null);
                    final Mono<String> storedText = Mono.justOrEmpty(stored.map(JsonNode::toString));
                    if (!isDue(now, storedChange, lastCheck.get(albumKey), lastFailure.get(albumKey), refreshInterval,
                            stablePeriod))
                        return storedText;
                    lastCheck.put(albumKey, now);
                    return fetch(event).flatMap(fresh -> {
                        lastFailure.remove(albumKey);
                        if (stored.isPresent() && fresh.get("riders").equals(stored.get().get("riders")))
                            return storedText;
                        return store(album, fresh).thenReturn(fresh.toString());
                    }).onErrorResume(ex -> {
                        lastFailure.put(albumKey, clock.instant());
                        log.warn("Cannot read the riders of event {}: {}", event, ex.toString());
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

    private Mono<JsonNode> get(final String uri) {
        return client.get().uri(uri).retrieve().bodyToMono(byte[].class).timeout(REQUEST_TIMEOUT).map(this::parse)
                .delaySubscription(pause);
    }

    private Mono<ObjectNode> fetch(final long event) {
        final String base = "/resultate/veranstaltungen/" + event + ".json";
        return get(base).flatMapMany(e -> Flux.fromIterable(e.path("pruefungen")))
                .concatMap(c -> get(base + "?pruefung_id=" + c.path("id").asLong())).collectList().map(results -> {
                    final TreeSet<Long> riders = new TreeSet<>();
                    for (final JsonNode result : results)
                        for (final JsonNode r : result.path("resultate"))
                            if (r.hasNonNull("reiter_id"))
                                riders.add(r.get("reiter_id").asLong());
                    final ObjectNode root = mapper.createObjectNode();
                    root.put("event", event);
                    root.put("changedAt", clock.instant().toString());
                    final ArrayNode array = root.putArray("riders");
                    riders.forEach(array::add);
                    return root;
                });
    }

    private Mono<Boolean> store(final GitAccess album, final ObjectNode document) {
        try {
            final File tempFile = File.createTempFile("fnch", ".json");
            Files.write(tempFile.toPath(), mapper.writeValueAsBytes(document));
            final Updater.CommitContext context = Updater.CommitContext.builder().message("update fnch riders")
                    .username("raoa").build();
            return album.createUpdater().flatMap(updater -> updater.importFile(tempFile.toPath(), FILENAME, true)
                    .flatMap(id -> updater.commit(context))).doFinally(signal -> tempFile.delete());
        } catch (IOException e) {
            return Mono.error(e);
        }
    }
}

package ch.bergturbenthal.raoa.libs.service.impl;

import ch.bergturbenthal.raoa.libs.service.AlbumResultsSource;
import ch.bergturbenthal.raoa.libs.service.GitAccess;
import ch.bergturbenthal.raoa.libs.service.Updater;
import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.fasterxml.jackson.databind.node.ObjectNode;
import java.io.File;
import java.io.IOException;
import java.nio.file.Files;
import java.time.Clock;
import java.time.Duration;
import java.time.Instant;
import java.util.Map;
import java.util.Optional;
import java.util.concurrent.ConcurrentHashMap;
import lombok.extern.slf4j.Slf4j;
import org.eclipse.jgit.lib.ObjectLoader;
import reactor.core.publisher.Mono;

/**
 * The common part of the sources whose data is kept in a hidden file of the album: where the album names its event
 * (label), the stored copy, the schedule and the commit.
 * <p>
 * Schedule ({@link #isDue}): the data of an event is final only days after it, so a copy is asked again every
 * {@link #interval} (per run of the process) as long as it changed within the stable period; a copy that stayed the
 * same that long is never asked again. The document stores the moment of its last change in {@value #CHANGED}; only a
 * change is committed.
 */
@Slf4j
abstract class AbstractStoredResults implements AlbumResultsSource {
    /** field of the document: when its content last changed */
    static final String CHANGED = "fetchedAt";
    /** how long a source that failed is left alone (an administrator can still ask it) */
    static final Duration RETRY_AFTER_FAILURE = Duration.ofMinutes(1);
    protected final ObjectMapper mapper = new ObjectMapper();
    protected final Clock clock;
    private final Duration stablePeriod;
    private final Map<String, Mono<String>> running = new ConcurrentHashMap<>();
    private final Map<String, Instant> lastCheck = new ConcurrentHashMap<>();
    private final Map<String, Instant> lastFailure = new ConcurrentHashMap<>();

    protected AbstractStoredResults(final Duration stablePeriod, final Clock clock) {
        this.stablePeriod = stablePeriod;
        this.clock = clock;
    }

    /** The label of the album that names the event. */
    protected abstract String label();

    /** The hidden file. */
    protected abstract String filename();

    /** Whether the value of the label can be used (is an event). */
    protected abstract boolean usable(String labelValue);

    /**
     * How long to wait between two questions at that moment; empty if the source must not be asked now (before the
     * event).
     */
    protected abstract Optional<Duration> interval(String labelValue, Instant now);

    /** Reads the source; {@code stored} is the document that is stored now, if any. Fails if there is nothing. */
    protected abstract Mono<ObjectNode> fetch(String labelValue, JsonNode stored);

    /** Whether two documents hold the same data (apart from the time). */
    protected abstract boolean sameContent(JsonNode stored, JsonNode fresh);

    static boolean isDue(final Instant now, final Optional<Duration> interval, final Instant changedAt,
            final Instant lastCheck, final Instant lastFailure, final Duration stable) {
        if (interval.isEmpty())
            return false;
        if (lastFailure != null && Duration.between(lastFailure, now).compareTo(RETRY_AFTER_FAILURE) < 0)
            return false;
        if (changedAt != null && Duration.between(changedAt, now).compareTo(stable) >= 0)
            return false;
        return lastCheck == null || Duration.between(lastCheck, now).compareTo(interval.get()) >= 0;
    }

    private Mono<String> labelValue(final GitAccess album) {
        return album.getMetadata().flatMap(meta -> {
            final Map<String, String> labels = meta.getLabels();
            final String value = labels == null ? null : labels.get(label());
            return value != null && usable(value) ? Mono.just(value) : Mono.<String> empty();
        });
    }

    private Mono<Optional<JsonNode>> stored(final GitAccess album) {
        return album.readObject(filename()).map(ObjectLoader::getBytes).map(this::parse).map(Optional::of)
                .onErrorResume(ex -> {
                    log.warn("Ignore the unreadable {} of an album of {}", filename(), name(), ex);
                    return Mono.empty();
                }).defaultIfEmpty(Optional.empty());
    }

    @Override
    public Mono<String> read(final GitAccess album) {
        return labelValue(album).flatMap(value -> stored(album))
                .flatMap(s -> Mono.justOrEmpty(s.map(JsonNode::toString)));
    }

    @Override
    public Mono<String> refreshIfDue(final GitAccess album) {
        return refresh(album, false);
    }

    @Override
    public Mono<String> refreshNow(final GitAccess album) {
        return refresh(album, true);
    }

    private Mono<String> refresh(final GitAccess album, final boolean force) {
        return labelValue(album).flatMap(value -> album.getFullPath().flatMap(key -> running.computeIfAbsent(key,
                k -> doRefresh(album, value, k, force).doFinally(s -> running.remove(k)).cache())));
    }

    private Mono<String> doRefresh(final GitAccess album, final String value, final String albumKey,
            final boolean force) {
        return stored(album).flatMap(stored -> {
            final Instant now = clock.instant();
            final Instant changedAt = stored.map(d -> Instant.parse(d.path(CHANGED).asText("1970-01-01T00:00:00Z")))
                    .orElse(null);
            final Mono<String> storedText = Mono.justOrEmpty(stored.map(JsonNode::toString));
            if (!force && !isDue(now, interval(value, now), changedAt, lastCheck.get(albumKey),
                    lastFailure.get(albumKey), stablePeriod))
                return storedText;
            lastCheck.put(albumKey, now);
            return fetch(value, stored.orElse(null)).flatMap(fresh -> {
                lastFailure.remove(albumKey);
                if (stored.isPresent() && sameContent(stored.get(), fresh))
                    return storedText;
                fresh.put(CHANGED, clock.instant().toString());
                return store(album, fresh).thenReturn(fresh.toString());
            }).onErrorResume(ex -> {
                lastFailure.put(albumKey, clock.instant());
                log.warn("Cannot read {} of {}: {}", name(), value, ex.toString());
                return storedText;
            });
        });
    }

    protected final JsonNode parse(final byte[] bytes) {
        try {
            return mapper.readTree(bytes);
        } catch (IOException e) {
            throw new IllegalStateException("Cannot read " + filename(), e);
        }
    }

    private Mono<Boolean> store(final GitAccess album, final ObjectNode document) {
        try {
            final File tempFile = File.createTempFile("results", ".json");
            Files.write(tempFile.toPath(), mapper.writeValueAsBytes(document));
            final Updater.CommitContext context = Updater.CommitContext.builder().message("update " + name())
                    .username("raoa").build();
            return album.createUpdater().flatMap(updater -> updater.importFile(tempFile.toPath(), filename(), true)
                    .flatMap(id -> updater.commit(context))).doFinally(signal -> tempFile.delete());
        } catch (IOException e) {
            return Mono.error(e);
        }
    }
}

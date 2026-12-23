package ch.bergturbenthal.raoa.libs.service.impl;

import ch.bergturbenthal.raoa.libs.properties.Properties;
import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.node.ArrayNode;
import com.fasterxml.jackson.databind.node.ObjectNode;
import java.time.Clock;
import java.time.Duration;
import java.time.Instant;
import java.util.Optional;
import java.util.TreeSet;
import org.springframework.beans.factory.annotation.Autowired;
import org.springframework.stereotype.Service;
import org.springframework.web.reactive.function.client.WebClient;
import reactor.core.publisher.Flux;
import reactor.core.publisher.Mono;

/**
 * The riders of a competition of Swiss Equestrian (info.swiss-equestrian.ch).
 * <p>
 * An album names its event in the label {@value #LABEL}. The ids of the riders (all classes of the event) are kept in
 * the album itself, in the hidden file {@value #FILENAME} (<code>{event, fetchedAt, riders:[id]}</code>), so a group
 * that is created later can be linked to the participants without asking the source again. The coordinator keeps the
 * file up to date (see {@link AbstractStoredResults}); the requests go one after the other with a pause, because the
 * source answers too many requests with 429.
 */
@Service
public class FnchService extends AbstractStoredResults {
    public static final String LABEL = "fnch-competition-id";
    public static final String FILENAME = ".fnch.json";
    private static final Duration REQUEST_TIMEOUT = Duration.ofSeconds(20);
    private final WebClient client;
    private final Duration refreshInterval;
    private final Duration pause;

    @Autowired
    public FnchService(final Properties properties) {
        this(properties, Clock.systemUTC());
    }

    FnchService(final Properties properties, final Clock clock) {
        super(properties.getFnch().getStablePeriod(), clock);
        final Properties.Fnch config = properties.getFnch();
        this.client = WebClient.builder().baseUrl(config.getBaseUrl()).build();
        this.refreshInterval = config.getRefreshInterval();
        this.pause = config.getRequestPause();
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

    @Override
    public String name() {
        return "fnch riders";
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
        return Optional.of(refreshInterval);
    }

    @Override
    protected boolean sameContent(final JsonNode stored, final JsonNode fresh) {
        return fresh.get("riders").equals(stored.get("riders"));
    }

    private Mono<JsonNode> get(final String uri) {
        return client.get().uri(uri).retrieve().bodyToMono(byte[].class).timeout(REQUEST_TIMEOUT).map(this::parse)
                .delaySubscription(pause);
    }

    @Override
    protected Mono<ObjectNode> fetch(final String labelValue, final JsonNode stored) {
        final long event = parseEvent(labelValue).orElseThrow();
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
                    final ArrayNode array = root.putArray("riders");
                    riders.forEach(array::add);
                    return root;
                });
    }
}

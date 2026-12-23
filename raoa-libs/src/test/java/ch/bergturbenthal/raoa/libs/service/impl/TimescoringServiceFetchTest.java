package ch.bergturbenthal.raoa.libs.service.impl;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

import ch.bergturbenthal.raoa.libs.model.AlbumMeta;
import ch.bergturbenthal.raoa.libs.service.GitAccess;
import ch.bergturbenthal.raoa.libs.service.Updater;
import ch.bergturbenthal.raoa.libs.properties.Properties;
import com.sun.net.httpserver.HttpServer;
import java.net.InetSocketAddress;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.time.Clock;
import java.time.Duration;
import java.time.Instant;
import java.time.ZoneOffset;
import java.util.Map;
import java.util.concurrent.atomic.AtomicInteger;
import java.util.concurrent.atomic.AtomicReference;
import java.util.stream.IntStream;
import org.eclipse.jgit.lib.Constants;
import org.eclipse.jgit.lib.ObjectId;
import org.eclipse.jgit.lib.ObjectLoader;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;
import reactor.core.publisher.Flux;
import reactor.core.publisher.Mono;
import reactor.core.scheduler.Schedulers;

/** The service against a local stand-in for the source and an album that keeps its file in memory. */
class TimescoringServiceFetchTest {
    private HttpServer source;
    private final AtomicInteger requests = new AtomicInteger();
    private final AtomicReference<String> version = new AtomicReference<>("1");
    private volatile boolean dressageGone;
    private final AtomicReference<byte[]> stored = new AtomicReference<>();
    private final AtomicInteger commits = new AtomicInteger();
    private Instant now = Instant.parse("2025-09-19T10:00:00Z");
    private TimescoringService service;

    @BeforeEach
    void start() throws Exception {
        source = HttpServer.create(new InetSocketAddress("127.0.0.1", 0), 0);
        source.createContext("/", exchange -> {
            requests.incrementAndGet();
            final String path = exchange.getRequestURI().getPath();
            byte[] body = null;
            if (dressageGone && path.contains("/JSON/Dressage"))
                body = null;
            else if (path.endsWith("/JSON/Dressage.json_update") || path.endsWith("/JSON/Marathon.json_update"))
                body = ("stamp" + version.get()).getBytes(StandardCharsets.UTF_8);
            else if (path.endsWith("/JSON/Dressage.json"))
                body = ("{\"results\":{\"Class\":{\"results\":[{\"naam\":\"A B\",\"nummer\":1,\"place\":"
                        + version.get() + "}]}}}").getBytes(StandardCharsets.UTF_8);
            else if (path.endsWith("/JSON/Marathon.json"))
                body = "{\"rijders\":[]}".getBytes(StandardCharsets.UTF_8);
            if (body == null) {
                exchange.sendResponseHeaders(404, -1);
            } else {
                exchange.sendResponseHeaders(200, body.length);
                exchange.getResponseBody().write(body);
            }
            exchange.close();
        });
        source.start();
        final Properties properties = new Properties();
        properties.getTimescoring().setBaseUrl("http://127.0.0.1:" + source.getAddress().getPort());
        properties.getTimescoring().setLiveInterval(Duration.ofMinutes(10));
        service = new TimescoringService(properties, new Clock() {
            @Override
            public java.time.ZoneId getZone() {
                return ZoneOffset.UTC;
            }

            @Override
            public Clock withZone(final java.time.ZoneId zone) {
                return this;
            }

            @Override
            public Instant instant() {
                return now;
            }
        });
    }

    @AfterEach
    void stop() {
        source.stop(0);
    }

    private GitAccess album() {
        return album("album-1", stored);
    }

    private GitAccess album(final String fullPath, final AtomicReference<byte[]> stored) {
        final Updater updater = (Updater) java.lang.reflect.Proxy.newProxyInstance(getClass().getClassLoader(),
                new Class<?>[] { Updater.class }, (proxy, method, args) -> {
                    switch (method.getName()) {
                        case "importFile":
                            stored.set(Files.readAllBytes((Path) args[0]));
                            return Mono.just(ObjectId.zeroId());
                        case "commit":
                            commits.incrementAndGet();
                            return Mono.just(true);
                        default:
                            throw new UnsupportedOperationException(method.getName());
                    }
                });
        return (GitAccess) java.lang.reflect.Proxy.newProxyInstance(getClass().getClassLoader(),
                new Class<?>[] { GitAccess.class }, (proxy, method, args) -> {
                    switch (method.getName()) {
                        case "getMetadata":
                            return Mono.just(AlbumMeta.builder()
                                    .labels(Map.of(TimescoringService.LABEL, "FRA/HARAS.20250917.20250921")).build());
                        case "getFullPath":
                            return Mono.just(fullPath);
                        case "readObject":
                            final byte[] data = stored.get();
                            return data == null ? Mono.empty()
                                    : Mono.just(new ObjectLoader.SmallObject(Constants.OBJ_BLOB, data));
                        case "createUpdater":
                            return Mono.just(updater);
                        default:
                            throw new UnsupportedOperationException(method.getName());
                    }
                });
    }

    /** Many clients at once: the source is asked once (a stamp and the data per file), not once per client. */
    private void askWithClients(final int clients) {
        final GitAccess album = album();
        Flux.fromStream(IntStream.range(0, clients).boxed())
                .flatMap(i -> service.refreshIfDue(album).subscribeOn(Schedulers.parallel()), clients).collectList()
                .block(Duration.ofSeconds(20));
    }

    @Test
    void manyClientsAtOnceAskTheSourceOnce() {
        askWithClients(50);
        // Dressage: stamp + data, Marathon: stamp + data, Cones: stamp (404) + data (404)
        assertEquals(6, requests.get());
        assertEquals(1, commits.get());
        assertNotNull(stored.get());
    }

    @Test
    void aPartThatIsGoneFromTheSourceStaysStored() {
        askWithClients(1);
        now = now.plus(Duration.ofMinutes(11));
        version.set("2");
        dressageGone = true;
        askWithClients(1);
        final String text = new String(stored.get(), StandardCharsets.UTF_8);
        assertTrue(text.contains("\"Dressage\""), text);
        assertTrue(text.contains("\"place\":1"), text);
    }

    @Test
    void anotherAlbumOfTheSameEventGetsItsOwnCopy() {
        askWithClients(1);
        final AtomicReference<byte[]> second = new AtomicReference<>();
        service.refreshIfDue(album("album-2", second)).block(Duration.ofSeconds(20));
        assertNotNull(second.get());
    }

    @Test
    void clientsWithinTheIntervalDoNotAskAgain() {
        askWithClients(5);
        final int after = requests.get();
        now = now.plus(Duration.ofMinutes(9));
        version.set("2");
        askWithClients(50);
        assertEquals(after, requests.get());
        assertEquals(1, commits.get());
    }

    @Test
    void afterTheIntervalOneAskIsEnoughAndOnlyNewResultsAreWritten() {
        askWithClients(5);
        // nothing new: asked again after the interval, but nothing is written
        now = now.plus(Duration.ofMinutes(11));
        final int before = requests.get();
        askWithClients(50);
        assertTrue(requests.get() > before);
        assertEquals(1, commits.get());
        // news: one more commit, however many clients ask
        now = now.plus(Duration.ofMinutes(11));
        version.set("2");
        askWithClients(50);
        assertEquals(2, commits.get());
        assertTrue(new String(stored.get(), StandardCharsets.UTF_8).contains("\"place\":2"));
    }

    @Test
    void readingNeverAsksTheSourceNorWrites() {
        final String text = service.read(album()).block(Duration.ofSeconds(20));
        assertEquals(null, text);
        assertEquals(0, requests.get());
        assertEquals(0, commits.get());
        askWithClients(1);
        assertEquals(1, commits.get());
        final int after = requests.get();
        assertNotNull(service.read(album()).block(Duration.ofSeconds(20)));
        assertEquals(after, requests.get());
    }

    @Test
    void anAdministratorAsksAgainWhateverTheSchedule() {
        askWithClients(1);
        final int after = requests.get();
        // within the interval the schedule says no
        service.refreshIfDue(album()).block(Duration.ofSeconds(20));
        assertEquals(after, requests.get());
        version.set("2");
        service.refreshNow(album()).block(Duration.ofSeconds(20));
        assertTrue(requests.get() > after);
        assertEquals(2, commits.get());
    }
}

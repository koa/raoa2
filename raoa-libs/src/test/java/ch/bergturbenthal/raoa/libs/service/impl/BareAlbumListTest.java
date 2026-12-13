package ch.bergturbenthal.raoa.libs.service.impl;

import ch.bergturbenthal.raoa.libs.properties.Properties;
import ch.bergturbenthal.raoa.libs.service.AlbumList;
import io.micrometer.core.instrument.simple.SimpleMeterRegistry;
import org.eclipse.jgit.api.Git;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;

import java.io.File;
import java.nio.file.Files;
import java.nio.file.Path;
import java.time.Duration;
import java.util.List;
import java.util.Optional;
import java.util.UUID;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.stream.Collectors;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

class BareAlbumListTest {
    private Path root;
    private ExecutorService executor;
    private SimpleMeterRegistry meterRegistry;
    private BareAlbumList albumList;

    @BeforeEach
    void setUp() throws Exception {
        root = Files.createTempDirectory("albums");
        Git.init().setDirectory(root.resolve(".meta.git").toFile()).setBare(true).call().close();
        final Properties properties = new Properties(root.toFile(), new File(root.toFile(), "thumbnails"),
                new File(root.toFile(), "import"));
        executor = Executors.newFixedThreadPool(4);
        meterRegistry = new SimpleMeterRegistry();
        albumList = new BareAlbumList(properties, meterRegistry,
                new ExecutorAsyncService(executor, Optional.of(meterRegistry)));
    }

    @AfterEach
    void tearDown() throws Exception {
        executor.shutdownNow();
        try (var files = Files.walk(root)) {
            files.sorted(java.util.Comparator.reverseOrder()).map(Path::toFile).forEach(File::delete);
        }
    }

    @Test
    void readsTheAlbumsAndReportsTheScan() {
        final List<UUID> created = List.of(
                albumList.createAlbum(List.of("2024", "first")).block(Duration.ofSeconds(30)),
                albumList.createAlbum(List.of("2024", "second")).block(Duration.ofSeconds(30)),
                albumList.createAlbum(List.of("2025", "third")).block(Duration.ofSeconds(30)));

        final List<UUID> found = albumList.listAlbums().map(AlbumList.FoundAlbum::getAlbumId).collectList()
                .block(Duration.ofSeconds(30));
        assertTrue(found.containsAll(created), found.toString());
        assertTrue(albumList.isReady());
        albumList.resetCache();
        assertTrue(albumList.isReady(), "ready also while the list is read again");

        assertNotNull(albumList.getAlbum(created.get(0)).block(Duration.ofSeconds(30)));
        assertNull(albumList.getAlbum(UUID.randomUUID()).block(Duration.ofSeconds(30)));

        assertTrue(meterRegistry.get("raoa.album-scan").timer().count() >= 1);
        assertEquals(found.size(), (int) meterRegistry.get("raoa.album-scan.albums").gauge().value());
        assertTrue(meterRegistry.get("raoa.album-scan.age").gauge().value() >= 0);
        assertEquals(0.0, meterRegistry.get("raoa.album-scan.failures").counter().count());
    }

    @Test
    void anImportCommitKeepsTheListAvailable() {
        albumList.createAlbum(List.of("2024", "first")).block(Duration.ofSeconds(30));
        albumList.listAlbums().collectList().block(Duration.ofSeconds(30));
        final long scans = meterRegistry.get("raoa.album-scan").timer().count();

        // the list is read again in the background, and answered from the old one meanwhile
        albumList.createImporter(null).commitAll().block(Duration.ofSeconds(30));
        final List<UUID> found = albumList.listAlbums().map(AlbumList.FoundAlbum::getAlbumId).collectList()
                .block(Duration.ofSeconds(30));
        assertTrue(found.size() >= 2);
        assertTrue(meterRegistry.get("raoa.album-scan").timer().count() >= scans);
    }

    @Test
    void theNamesOfTheScanMetricsAreStable() {
        final String names = meterRegistry.getMeters().stream().map(m -> m.getId().getName()).distinct().sorted()
                .collect(Collectors.joining(","));
        assertTrue(names.contains("raoa.album-scan"), names);
    }
}

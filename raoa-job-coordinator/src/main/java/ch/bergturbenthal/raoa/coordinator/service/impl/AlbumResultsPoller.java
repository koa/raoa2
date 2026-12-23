package ch.bergturbenthal.raoa.coordinator.service.impl;

import ch.bergturbenthal.raoa.libs.service.AlbumList;
import ch.bergturbenthal.raoa.libs.service.AlbumResultsSource;
import io.micrometer.core.instrument.Counter;
import io.micrometer.core.instrument.MeterRegistry;
import io.micrometer.core.instrument.Timer;
import java.time.Duration;
import java.util.List;
import lombok.extern.slf4j.Slf4j;
import org.springframework.scheduling.annotation.Scheduled;
import org.springframework.stereotype.Service;
import reactor.core.publisher.Flux;
import reactor.core.publisher.Mono;

/**
 * Keeps the data that albums hold from external sources (competition results, riders; see {@link AlbumResultsSource})
 * up to date. Every source decides by its own schedule whether it asks (daily until the data stayed the same for 14
 * days, every 10 minutes while a competition runs), so this only has to look at the albums often enough. The viewer
 * never asks the sources by itself, it reads the stored files (an administrator can ask a single album at once).
 */
@Slf4j
@Service
public class AlbumResultsPoller {
    private final AlbumList albumList;
    private final List<AlbumResultsSource> sources;
    private final Timer timer;
    private final Counter failures;

    public AlbumResultsPoller(final AlbumList albumList, final List<AlbumResultsSource> sources,
            final MeterRegistry meterRegistry) {
        this.albumList = albumList;
        this.sources = sources;
        timer = Timer.builder("raoa.album-results").description("Duration of a run over the external album data")
                .register(meterRegistry);
        failures = Counter.builder("raoa.album-results.failures").description("Albums whose external data failed")
                .register(meterRegistry);
    }

    @Scheduled(fixedDelay = 2 * 60 * 1000, initialDelay = 2 * 60 * 1000)
    public void poll() {
        if (!albumList.isReady())
            return;
        try {
            timer.record(() -> albumList.listAlbums().concatMap(album -> Flux.fromIterable(sources)
                    .concatMap(source -> source.refreshIfDue(album.getAccess()).onErrorResume(ex -> {
                        failures.increment();
                        log.warn("External data {} of album {} failed", source.name(), album.getAlbumId(), ex);
                        return Mono.empty();
                    }))).then().block(Duration.ofHours(1)));
        } catch (Exception ex) {
            failures.increment();
            log.warn("Run over the external album data failed", ex);
        }
    }
}

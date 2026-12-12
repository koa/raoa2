package ch.bergturbenthal.raoa.coordinator.service.impl;

import ch.bergturbenthal.raoa.coordinator.model.CoordinatorProperties;
import ch.bergturbenthal.raoa.coordinator.service.RemoteMediaProcessor;
import io.fabric8.kubernetes.api.model.Quantity;
import java.net.URLEncoder;
import java.nio.charset.StandardCharsets;
import java.util.Collection;
import java.util.Map;
import java.util.UUID;
import java.util.stream.Collectors;
import lombok.extern.slf4j.Slf4j;
import org.springframework.context.annotation.Profile;
import org.springframework.stereotype.Service;
import reactor.core.publisher.Mono;
import reactor.core.scheduler.Schedulers;

/**
 * Runs the media processor as local process instead of a Kubernetes job. Only for development without a cluster
 * (profile "local"); the command is configured with raoa.coordinator.local-processor-command.
 */
@Slf4j
@Service
@Profile("local")
public class LocalMediaProcessor implements RemoteMediaProcessor {
    private final CoordinatorProperties properties;

    public LocalMediaProcessor(final CoordinatorProperties properties) {
        this.properties = properties;
    }

    @Override
    public Mono<Boolean> processFiles(final UUID album, final Collection<String> files,
            final Map<String, Quantity> additionalResources) {
        return Mono.fromCallable(() -> {
            if (properties.getLocalProcessorCommand().isEmpty())
                throw new IllegalStateException("raoa.coordinator.local-processor-command is not configured");
            final ProcessBuilder builder = new ProcessBuilder(properties.getLocalProcessorCommand());
            // same contract as the Kubernetes job
            builder.environment().put("RAOA_JOB_REPOSITORY", album.toString());
            builder.environment().put("RAOA_JOB_FILES", files.stream()
                    .map(s -> URLEncoder.encode(s, StandardCharsets.UTF_8)).collect(Collectors.joining(",")));
            builder.redirectErrorStream(true);
            final Process process = builder.start();
            try {
                final String output = new String(process.getInputStream().readAllBytes(), StandardCharsets.UTF_8);
                final int exit = process.waitFor();
                if (exit != 0)
                    log.warn("Media processor for {} exited with {}:\n{}", album, exit, output);
                else
                    log.debug("Media processor for {}:\n{}", album, output);
                return exit == 0;
            } finally {
                process.destroy();
            }
        }).subscribeOn(Schedulers.boundedElastic());
    }

    @Override
    public void close() {
    }
}

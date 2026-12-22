package ch.bergturbenthal.raoa.viewer.service.impl;

import ch.bergturbenthal.raoa.libs.service.AlbumList;
import org.springframework.boot.health.contributor.Health;
import org.springframework.boot.health.contributor.HealthIndicator;
import org.springframework.stereotype.Component;

/**
 * Down until the list of the albums has been read once. The readiness probe of the pod asks for the health, so a new
 * pod (e.g. started by the autoscaler) gets no requests that would have to wait for the disk, or run into the timeout
 * of the git servlet. Once there is a list it stays up: an old list is answered while a new one is read.
 */
@Component
public class AlbumListHealthIndicator implements HealthIndicator {
    private final AlbumList albumList;

    public AlbumListHealthIndicator(final AlbumList albumList) {
        this.albumList = albumList;
    }

    @Override
    public Health health() {
        return albumList.isReady() ? Health.up().build()
                : Health.down().withDetail("reason", "the list of the albums is not read yet").build();
    }
}

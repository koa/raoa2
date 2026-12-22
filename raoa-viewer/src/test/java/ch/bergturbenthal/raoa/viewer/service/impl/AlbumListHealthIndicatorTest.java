package ch.bergturbenthal.raoa.viewer.service.impl;

import ch.bergturbenthal.raoa.libs.service.AlbumList;
import org.junit.jupiter.api.Test;
import org.springframework.boot.health.contributor.Status;

import java.lang.reflect.Proxy;
import java.util.concurrent.atomic.AtomicBoolean;

import static org.junit.jupiter.api.Assertions.assertEquals;

class AlbumListHealthIndicatorTest {
    @Test
    void isDownUntilTheListIsRead() {
        final AtomicBoolean ready = new AtomicBoolean();
        final AlbumList albumList = (AlbumList) Proxy.newProxyInstance(getClass().getClassLoader(),
                new Class<?>[] { AlbumList.class }, (proxy, method, args) -> ready.get());
        final AlbumListHealthIndicator indicator = new AlbumListHealthIndicator(albumList);

        assertEquals(Status.DOWN, indicator.health().getStatus());
        ready.set(true);
        assertEquals(Status.UP, indicator.health().getStatus());
    }
}

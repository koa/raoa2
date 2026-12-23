package ch.bergturbenthal.raoa.elastic;

import static org.junit.jupiter.api.Assertions.assertEquals;

import java.util.Map;
import org.junit.jupiter.api.Test;
import org.springframework.boot.context.properties.bind.Binder;
import org.springframework.boot.context.properties.source.MapConfigurationPropertySource;

class PeerPropertiesTest {
    @Test
    void bindsTheSecret() {
        final PeerProperties properties = new Binder(
                new MapConfigurationPropertySource(Map.of("raoa.peer.secret", "geheim")))
                        .bind("raoa.peer", PeerProperties.class).get();
        assertEquals("geheim", properties.getSecret());
    }
}

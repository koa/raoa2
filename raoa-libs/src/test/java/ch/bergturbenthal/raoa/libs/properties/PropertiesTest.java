package ch.bergturbenthal.raoa.libs.properties;

import static org.junit.jupiter.api.Assertions.assertEquals;

import java.io.File;
import java.time.ZoneId;
import java.util.Map;
import org.junit.jupiter.api.Test;
import org.springframework.boot.context.properties.bind.Binder;
import org.springframework.boot.context.properties.source.MapConfigurationPropertySource;

class PropertiesTest {
    @Test
    void everySettingIsReadFromTheConfiguration() {
        final Properties properties = new Binder(new MapConfigurationPropertySource(Map.of("raoa.repository", "/data",
                "raoa.thumbnail-dir", "/cache", "raoa.import-dir", "/import", "raoa.max-concurrent", "20",
                "raoa.async-thread-count", "4", "raoa.time-zone", "Europe/Zurich", "raoa.superuser", "abc")))
                        .bind("raoa", Properties.class).get();
        assertEquals(new File("/data"), properties.getRepository());
        assertEquals(new File("/cache"), properties.getThumbnailDir());
        assertEquals(new File("/import"), properties.getImportDir());
        // these were left at their defaults while the class was bound through a constructor
        assertEquals(20, properties.getMaxConcurrent());
        assertEquals(4, properties.getAsyncThreadCount());
        assertEquals(ZoneId.of("Europe/Zurich"), properties.getTimeZone().toZoneId());
        assertEquals("abc", properties.getSuperuser());
    }

    @Test
    void theConstructorOfTheTestsStillWorks() {
        final Properties properties = new Properties(new File("/a"), new File("/b"), new File("/c"));
        assertEquals(new File("/a"), properties.getRepository());
        assertEquals(30, properties.getMaxConcurrent());
    }
}

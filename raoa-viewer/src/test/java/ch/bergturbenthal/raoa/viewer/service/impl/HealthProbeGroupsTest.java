package ch.bergturbenthal.raoa.viewer.service.impl;

import ch.bergturbenthal.raoa.libs.service.AlbumList;
import org.junit.jupiter.api.Test;
import org.springframework.boot.health.autoconfigure.application.AvailabilityHealthContributorAutoConfiguration;
import org.springframework.boot.health.autoconfigure.actuate.endpoint.AvailabilityProbesAutoConfiguration;
import org.springframework.boot.health.autoconfigure.contributor.HealthContributorAutoConfiguration;
import org.springframework.boot.health.autoconfigure.registry.HealthContributorRegistryAutoConfiguration;
import org.springframework.boot.health.autoconfigure.actuate.endpoint.HealthEndpointAutoConfiguration;
import org.springframework.boot.health.contributor.Health;
import org.springframework.boot.health.actuate.endpoint.HealthEndpoint;
import org.springframework.boot.health.contributor.HealthIndicator;
import org.springframework.boot.health.contributor.Status;
import org.springframework.boot.autoconfigure.AutoConfigurations;
import org.springframework.boot.autoconfigure.availability.ApplicationAvailabilityAutoConfiguration;
import org.springframework.boot.availability.AvailabilityChangeEvent;
import org.springframework.boot.availability.LivenessState;
import org.springframework.boot.availability.ReadinessState;
import org.springframework.boot.test.context.runner.ApplicationContextRunner;

import java.io.FileInputStream;
import java.io.InputStream;
import java.lang.reflect.Proxy;
import java.util.Properties;
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.concurrent.atomic.AtomicReference;

import static org.junit.jupiter.api.Assertions.assertEquals;

/**
 * The probes of the pod: the readiness waits for the list of the albums, the liveness does not (but still reports a
 * broken elasticsearch, as before). Uses the real application.properties.
 */
class HealthProbeGroupsTest {
    @Test
    void onlyTheReadinessWaitsForTheListOfTheAlbums() throws Exception {
        final Properties properties = new Properties();
        try (InputStream in = new FileInputStream("src/main/resources/application.properties")) {
            properties.load(in);
        }
        final AtomicBoolean listRead = new AtomicBoolean();
        final AtomicReference<Status> elasticsearch = new AtomicReference<>(Status.UP);
        final AlbumList albumList = (AlbumList) Proxy.newProxyInstance(getClass().getClassLoader(),
                new Class<?>[] { AlbumList.class }, (proxy, method, args) -> listRead.get());

        new ApplicationContextRunner()
                .withConfiguration(AutoConfigurations.of(ApplicationAvailabilityAutoConfiguration.class,
                        AvailabilityHealthContributorAutoConfiguration.class, AvailabilityProbesAutoConfiguration.class,
                        HealthContributorAutoConfiguration.class, HealthContributorRegistryAutoConfiguration.class,
                        HealthEndpointAutoConfiguration.class))
                .withBean("albumListHealthIndicator", HealthIndicator.class,
                        () -> new AlbumListHealthIndicator(albumList))
                .withBean("elasticSearchHealthIndicator", HealthIndicator.class,
                        () -> () -> Health.status(elasticsearch.get()).build())
                .withPropertyValues(
                        properties.stringPropertyNames().stream().filter(name -> name.startsWith("management."))
                                .map(name -> name + "=" + properties.getProperty(name)).toArray(String[]::new))
                .run(context -> {
                    AvailabilityChangeEvent.publish(context, LivenessState.CORRECT);
                    AvailabilityChangeEvent.publish(context, ReadinessState.ACCEPTING_TRAFFIC);
                    final HealthEndpoint health = context.getBean(HealthEndpoint.class);

                    // started, the list is not read yet
                    assertEquals(Status.DOWN, health.healthForPath("readiness").getStatus());
                    assertEquals(Status.UP, health.healthForPath("liveness").getStatus());

                    listRead.set(true);
                    assertEquals(Status.UP, health.healthForPath("readiness").getStatus());
                    assertEquals(Status.UP, health.healthForPath("liveness").getStatus());

                    // a broken elasticsearch is seen by both, as by the single health before
                    elasticsearch.set(Status.DOWN);
                    assertEquals(Status.DOWN, health.healthForPath("liveness").getStatus());
                    assertEquals(Status.DOWN, health.healthForPath("readiness").getStatus());
                    elasticsearch.set(Status.UP);

                    // a pod that is shutting down leaves the load balancing, but is not restarted
                    AvailabilityChangeEvent.publish(context, ReadinessState.REFUSING_TRAFFIC);
                    assertEquals(Status.OUT_OF_SERVICE, health.healthForPath("readiness").getStatus());
                    assertEquals(Status.UP, health.healthForPath("liveness").getStatus());
                });
    }
}

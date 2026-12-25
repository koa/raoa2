package ch.bergturbenthal.raoa.elastic.repository;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import ch.bergturbenthal.raoa.elastic.model.AlbumData;
import java.time.Instant;
import java.util.Map;
import java.util.UUID;
import org.junit.jupiter.api.Test;
import reactor.core.publisher.Flux;

class AlbumDataRepositoryTest {
    @Test
    void keepsAnAlbumWithoutPhotosWithoutATime() {
        final UUID dated = UUID.randomUUID();
        final UUID empty = UUID.randomUUID();
        final Instant time = Instant.parse("2014-06-01T12:00:00Z");

        final Map<UUID, Instant> times = AlbumDataRepository
                .timesOf(Flux.just(AlbumData.builder().repositoryId(dated).createTime(time).build(),
                        AlbumData.builder().repositoryId(empty).build()))
                .block();

        assertEquals(time, times.get(dated));
        assertTrue(times.containsKey(empty), "in the index, so it is offered");
        assertNull(times.get(empty));
    }

    @Test
    void anIndexThatCannotBeReadIsAnErrorNotAnEmptyMap() {
        assertThrows(IllegalStateException.class,
                () -> AlbumDataRepository.timesOf(Flux.error(new IllegalStateException("index down"))).block());
    }
}

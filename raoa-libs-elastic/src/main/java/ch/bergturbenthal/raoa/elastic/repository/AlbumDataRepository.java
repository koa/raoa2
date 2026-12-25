package ch.bergturbenthal.raoa.elastic.repository;

import ch.bergturbenthal.raoa.elastic.model.AlbumData;
import java.time.Instant;
import java.util.HashMap;
import java.util.Map;
import java.util.UUID;
import org.springframework.data.repository.reactive.ReactiveCrudRepository;
import reactor.core.publisher.Flux;
import reactor.core.publisher.Mono;

public interface AlbumDataRepository extends ReactiveCrudRepository<AlbumData, UUID> {
    Flux<AlbumData> findByEntryCountGreaterThan(int count);

    /**
     * Every album of the index with the timestamp it is sorted by ({@link AlbumData#getCreateTime()}; null for an album
     * without photos): what an instance offers to a paired one ({@code AlbumHead.offered}). An index that cannot be
     * read is an error, not an empty map.
     */
    default Mono<Map<UUID, Instant>> albumTimes() {
        return timesOf(findAll());
    }

    static Mono<Map<UUID, Instant>> timesOf(final Flux<AlbumData> albums) {
        // a HashMap: the time of an album without photos is null, which Collectors.toMap refuses
        return albums.collect(HashMap::new,
                (times, album) -> times.put(album.getRepositoryId(), album.getCreateTime()));
    }
}

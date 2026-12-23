package ch.bergturbenthal.raoa.elastic.repository;

import ch.bergturbenthal.raoa.elastic.model.PeerSyncState;
import java.util.UUID;
import org.springframework.data.repository.reactive.ReactiveCrudRepository;

public interface PeerSyncStateRepository extends ReactiveCrudRepository<PeerSyncState, UUID> {
}

package ch.bergturbenthal.raoa.elastic.repository;

import ch.bergturbenthal.raoa.elastic.model.PeerChange;
import java.util.UUID;
import org.springframework.data.repository.reactive.ReactiveCrudRepository;

public interface PeerChangeRepository extends ReactiveCrudRepository<PeerChange, UUID> {
}

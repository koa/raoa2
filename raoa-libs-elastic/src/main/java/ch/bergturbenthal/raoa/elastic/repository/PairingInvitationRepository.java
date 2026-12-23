package ch.bergturbenthal.raoa.elastic.repository;

import ch.bergturbenthal.raoa.elastic.model.PairingInvitation;
import org.springframework.data.repository.reactive.ReactiveCrudRepository;

public interface PairingInvitationRepository extends ReactiveCrudRepository<PairingInvitation, String> {
}

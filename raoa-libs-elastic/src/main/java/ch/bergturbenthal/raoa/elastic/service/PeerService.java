package ch.bergturbenthal.raoa.elastic.service;

import ch.bergturbenthal.raoa.elastic.model.Peer;
import ch.bergturbenthal.raoa.elastic.model.User;
import java.util.UUID;
import reactor.core.publisher.Flux;
import reactor.core.publisher.Mono;

/** The instances that this one is paired with. */
public interface PeerService {
    Flux<Peer> listPeers();

    Mono<Peer> findPeer(UUID id);

    Mono<Peer> save(Peer peer);

    Mono<Void> remove(UUID id);

    /**
     * Checks the login of another instance.
     *
     * @return the identity of the instance (may read every album), empty if the id or the token is wrong
     */
    Mono<User> authenticate(UUID peerId, String token);
}

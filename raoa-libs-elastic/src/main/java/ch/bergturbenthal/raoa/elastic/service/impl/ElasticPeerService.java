package ch.bergturbenthal.raoa.elastic.service.impl;

import ch.bergturbenthal.raoa.elastic.model.Peer;
import ch.bergturbenthal.raoa.elastic.model.User;
import ch.bergturbenthal.raoa.elastic.repository.PeerRepository;
import ch.bergturbenthal.raoa.elastic.service.PeerService;
import java.util.UUID;
import org.springframework.data.elasticsearch.client.elc.ReactiveElasticsearchTemplate;
import org.springframework.stereotype.Service;
import reactor.core.publisher.Flux;
import reactor.core.publisher.Mono;

@Service
public class ElasticPeerService implements PeerService {
    private final PeerRepository peerRepository;
    private final ReactiveElasticsearchTemplate template;

    public ElasticPeerService(final PeerRepository peerRepository, final ReactiveElasticsearchTemplate template) {
        this.peerRepository = peerRepository;
        this.template = template;
    }

    private Mono<Void> refresh() {
        // the list is read right after a change
        return template.indexOps(Peer.class).refresh();
    }

    @Override
    public Flux<Peer> listPeers() {
        return peerRepository.findAll();
    }

    @Override
    public Mono<Peer> findPeer(final UUID id) {
        return peerRepository.findById(id);
    }

    @Override
    public Mono<Peer> save(final Peer peer) {
        return peerRepository.save(peer).flatMap(saved -> refresh().thenReturn(saved));
    }

    @Override
    public Mono<Void> remove(final UUID id) {
        return peerRepository.deleteById(id).then(refresh());
    }

    @Override
    public Mono<User> authenticate(final UUID peerId, final String token) {
        return peerRepository.findById(peerId).filter(peer -> peer.acceptsToken(token)).map(Peer::asUser);
    }
}

package ch.bergturbenthal.raoa.elastic.service.impl;

import ch.bergturbenthal.raoa.elastic.model.PairingInvitation;
import ch.bergturbenthal.raoa.elastic.model.Peer;
import ch.bergturbenthal.raoa.elastic.model.PeerChange;
import ch.bergturbenthal.raoa.elastic.model.PeerSyncState;
import ch.bergturbenthal.raoa.elastic.model.User;
import ch.bergturbenthal.raoa.elastic.repository.PairingInvitationRepository;
import ch.bergturbenthal.raoa.elastic.repository.PeerChangeRepository;
import ch.bergturbenthal.raoa.elastic.repository.PeerRepository;
import ch.bergturbenthal.raoa.elastic.repository.PeerSyncStateRepository;
import ch.bergturbenthal.raoa.elastic.service.PeerService;
import java.time.Instant;
import java.util.UUID;
import org.springframework.data.elasticsearch.client.elc.ReactiveElasticsearchTemplate;
import org.springframework.stereotype.Service;
import reactor.core.publisher.Flux;
import reactor.core.publisher.Mono;

@Service
public class ElasticPeerService implements PeerService {
    private final PeerRepository peerRepository;
    private final PairingInvitationRepository invitationRepository;
    private final PeerSyncStateRepository syncStateRepository;
    private final PeerChangeRepository changeRepository;
    private final ReactiveElasticsearchTemplate template;

    public ElasticPeerService(final PeerRepository peerRepository,
            final PairingInvitationRepository invitationRepository, final PeerSyncStateRepository syncStateRepository,
            final PeerChangeRepository changeRepository, final ReactiveElasticsearchTemplate template) {
        this.changeRepository = changeRepository;
        this.syncStateRepository = syncStateRepository;
        this.peerRepository = peerRepository;
        this.invitationRepository = invitationRepository;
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
        return peerRepository.deleteById(id).then(syncStateRepository.deleteById(id))
                .then(changeRepository.deleteById(id)).then(refresh());
    }

    @Override
    public Mono<PeerSyncState> findSyncState(final UUID peerId) {
        return syncStateRepository.findById(peerId);
    }

    @Override
    public Mono<PeerSyncState> saveSyncState(final PeerSyncState state) {
        return syncStateRepository.save(state);
    }

    @Override
    public Mono<PeerChange> recordChange(final UUID peerId, final Instant time, final int albums,
            final boolean immediately) {
        return changeRepository.findById(peerId).map(PeerChange::isImmediately).defaultIfEmpty(false)
                .flatMap(asked -> changeRepository.save(PeerChange.builder().peerId(peerId).time(time).albums(albums)
                        .immediately(asked || immediately).build()));
    }

    @Override
    public Flux<PeerChange> findChanges() {
        return changeRepository.findAll();
    }

    @Override
    public Mono<Void> clearChange(final PeerChange handled) {
        return changeRepository.findById(handled.getPeerId())
                .filter(current -> current.getTime().equals(handled.getTime()))
                .flatMap(current -> changeRepository.deleteById(current.getPeerId()));
    }

    @Override
    public Mono<User> authenticate(final UUID peerId, final String token) {
        return peerRepository.findById(peerId).filter(peer -> peer.acceptsToken(token)).map(Peer::asUser);
    }

    @Override
    public Mono<PairingInvitation> saveInvitation(final PairingInvitation invitation) {
        return invitationRepository.save(invitation)
                .flatMap(saved -> template.indexOps(PairingInvitation.class).refresh().thenReturn(saved));
    }

    @Override
    public Mono<Boolean> consumeInvitation(final String secret) {
        final String id = Peer.hashToken(secret);
        return invitationRepository.findById(id).flatMap(invitation -> invitationRepository.deleteById(id)
                .thenReturn(invitation.getValidUntil().isAfter(Instant.now()))).defaultIfEmpty(false);
    }
}

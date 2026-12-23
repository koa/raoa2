package ch.bergturbenthal.raoa.elastic.service;

import ch.bergturbenthal.raoa.elastic.model.PairingInvitation;
import ch.bergturbenthal.raoa.elastic.model.Peer;
import ch.bergturbenthal.raoa.elastic.model.PeerChange;
import ch.bergturbenthal.raoa.elastic.model.PeerSyncState;
import ch.bergturbenthal.raoa.elastic.model.User;
import java.time.Instant;
import java.util.UUID;
import reactor.core.publisher.Flux;
import reactor.core.publisher.Mono;

/** The instances that this one is paired with. */
public interface PeerService {
    Flux<Peer> listPeers();

    Mono<Peer> findPeer(UUID id);

    Mono<Peer> save(Peer peer);

    /** Removes the peer and what is known about its synchronization. */
    Mono<Void> remove(UUID id);

    /** @return how the last synchronization went; empty if there was none yet */
    Mono<PeerSyncState> findSyncState(UUID peerId);

    Mono<PeerSyncState> saveSyncState(PeerSyncState state);

    /**
     * A paired instance has news, or somebody asks for a run: remembers it for the coordinator (a second call only
     * moves the time; a request for an immediate run is kept until the note is handled).
     *
     * @param immediately
     *            asked for on the page: no waiting for the gap between two runs
     */
    Mono<PeerChange> recordChange(UUID peerId, Instant time, int albums, boolean immediately);

    /** The news of paired instances that nobody handled yet. */
    Flux<PeerChange> findChanges();

    /**
     * The news was handled: deletes it, unless the instance called again in the meantime (then the time is another one
     * and the news stays for the next run).
     */
    Mono<Void> clearChange(PeerChange handled);

    /**
     * Checks the login of another instance.
     *
     * @return the identity of the instance (may read every album), empty if the id or the token is wrong
     */
    Mono<User> authenticate(UUID peerId, String token);

    /** Remembers the secret of a pairing code that was handed out. */
    Mono<PairingInvitation> saveInvitation(PairingInvitation invitation);

    /**
     * Uses up the invitation of the secret.
     *
     * @return true if there was one that had not expired; it is deleted either way (two logins at the very same moment
     *         may both get it, which only makes two pairings)
     */
    Mono<Boolean> consumeInvitation(String secret);
}

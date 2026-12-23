package ch.bergturbenthal.raoa.coordinator.service.impl.sync;

import ch.bergturbenthal.raoa.elastic.model.PeerSyncState;
import ch.bergturbenthal.raoa.libs.sync.AlbumHead;
import ch.bergturbenthal.raoa.libs.sync.ChangeNotice;
import java.util.List;
import java.util.UUID;

/** Asks a paired instance which albums it has. */
public interface PeerAlbumsClient {
    /** The other instance cannot be asked: the reason is the kind of problem that the page shows. */
    class ProblemException extends Exception {
        private final PeerSyncState.Problem problem;

        public ProblemException(final PeerSyncState.Problem problem, final String message, final Throwable cause) {
            super(message, cause);
            this.problem = problem;
        }

        public PeerSyncState.Problem getProblem() {
            return problem;
        }
    }

    /**
     * @param baseUrl
     *            the address of the other instance
     * @param peerId
     *            the user name: the id that the other instance knows this one by
     * @param token
     *            the password
     */
    List<AlbumHead> albums(String baseUrl, UUID peerId, String token) throws ProblemException;

    /**
     * Tells the other instance that albums have a new state; it then fetches without waiting for its next round.
     *
     * @param albums
     *            the albums that changed (at most {@link ChangeNotice#MAX_ALBUMS})
     */
    void notifyChange(String baseUrl, UUID peerId, String token, List<UUID> albums) throws ProblemException;
}

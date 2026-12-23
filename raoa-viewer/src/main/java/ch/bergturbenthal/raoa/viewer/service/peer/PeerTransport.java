package ch.bergturbenthal.raoa.viewer.service.peer;

import java.util.UUID;
import reactor.core.publisher.Mono;

/** The calls to another instance. */
public interface PeerTransport {
    /** The body of the call that hands in a pairing code. */
    record RedeemRequest(String secret, String baseUrl, UUID peerId, String token) {
    }

    /** The answer: the access of the other instance into the one that issued the code. */
    record RedeemResponse(UUID peerId, String token) {
    }

    /** What an instance tells about itself to a paired one. */
    record Status(int albums) {
    }

    /**
     * Hands in the pairing code.
     *
     * @throws PairingException
     *             the other instance refused it, or cannot be reached
     */
    Mono<RedeemResponse> redeem(String baseUrl, RedeemRequest request);

    /**
     * Asks a paired instance for its status, logged in as the pairing.
     *
     * @throws PairingException
     *             the other instance refused the login, or cannot be reached
     */
    Mono<Status> status(String baseUrl, UUID peerId, String token);
}

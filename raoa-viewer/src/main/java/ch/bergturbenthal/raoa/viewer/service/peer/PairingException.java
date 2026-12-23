package ch.bergturbenthal.raoa.viewer.service.peer;

/** Why a pairing or a call to a paired instance failed. */
public class PairingException extends RuntimeException {
    public enum Failure {
        /** this instance has no <code>raoa.peer.secret</code> */
        NOT_CONFIGURED,
        /** the code is not a pairing code, or not for an address that can be used */
        INVALID_CODE,
        /** the other instance does not accept it (wrong or used or expired code, wrong login) */
        REJECTED,
        /** the other instance gave no answer */
        UNREACHABLE
    }

    private final Failure failure;

    public PairingException(final Failure failure, final String message) {
        super(message);
        this.failure = failure;
    }

    public PairingException(final Failure failure, final String message, final Throwable cause) {
        super(message, cause);
        this.failure = failure;
    }

    public Failure getFailure() {
        return failure;
    }
}

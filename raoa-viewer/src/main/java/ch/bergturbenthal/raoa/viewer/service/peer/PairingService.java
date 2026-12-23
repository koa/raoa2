package ch.bergturbenthal.raoa.viewer.service.peer;

import ch.bergturbenthal.raoa.elastic.model.PairingInvitation;
import ch.bergturbenthal.raoa.elastic.model.Peer;
import ch.bergturbenthal.raoa.elastic.service.PeerService;
import ch.bergturbenthal.raoa.elastic.service.impl.PeerCipher;
import ch.bergturbenthal.raoa.viewer.service.peer.PairingException.Failure;
import java.net.URI;
import java.net.URISyntaxException;
import java.nio.charset.StandardCharsets;
import java.time.Clock;
import java.time.Duration;
import java.time.Instant;
import java.util.Base64;
import java.util.UUID;
import lombok.extern.slf4j.Slf4j;
import org.springframework.beans.factory.annotation.Autowired;
import org.springframework.stereotype.Service;
import reactor.core.publisher.Mono;

/**
 * Pairs this instance with another one: one side hands out a code (its address and a secret that is valid once), the
 * other side hands it in at that address. Both sides then know each other and have a token for each direction, see
 * {@link Peer}.
 */
@Slf4j
@Service
public class PairingService {
    public static final Duration INVITATION_VALIDITY = Duration.ofMinutes(15);
    private static final String CODE_PREFIX = "raoa-pair:";

    /** A code that was handed out. */
    public record Invitation(String code, Instant validUntil) {
    }

    /** The content of a code. */
    record Code(String baseUrl, String secret) {
        String encode() {
            return CODE_PREFIX + Base64.getUrlEncoder().withoutPadding()
                    .encodeToString((baseUrl + "\n" + secret).getBytes(StandardCharsets.UTF_8));
        }

        static Code decode(final String text) {
            try {
                final String trimmed = text == null ? "" : text.trim();
                if (!trimmed.startsWith(CODE_PREFIX))
                    throw new PairingException(Failure.INVALID_CODE, "Not a pairing code");
                final String[] parts = new String(
                        Base64.getUrlDecoder().decode(trimmed.substring(CODE_PREFIX.length())), StandardCharsets.UTF_8)
                                .split("\n", -1);
                if (parts.length != 2 || parts[1].isBlank())
                    throw new PairingException(Failure.INVALID_CODE, "Damaged pairing code");
                return new Code(normalizeBaseUrl(parts[0]), parts[1]);
            } catch (IllegalArgumentException e) {
                throw new PairingException(Failure.INVALID_CODE, "Damaged pairing code", e);
            }
        }
    }

    private final PeerService peers;
    private final PeerCipher cipher;
    private final PeerTransport transport;
    private final Clock clock;

    @Autowired
    public PairingService(final PeerService peers, final PeerCipher cipher, final PeerTransport transport) {
        this(peers, cipher, transport, Clock.systemUTC());
    }

    PairingService(final PeerService peers, final PeerCipher cipher, final PeerTransport transport, final Clock clock) {
        this.peers = peers;
        this.cipher = cipher;
        this.transport = transport;
        this.clock = clock;
    }

    /**
     * @return the address as <code>scheme://host[:port]</code> without a path
     *
     * @throws PairingException
     *             the text is no address that can be used
     */
    static String normalizeBaseUrl(final String text) {
        try {
            final URI uri = new URI(text == null ? "" : text.trim());
            final String scheme = uri.getScheme();
            if (scheme == null || !(scheme.equals("https") || scheme.equals("http")) || uri.getHost() == null
                    || uri.getUserInfo() != null || uri.getQuery() != null || uri.getFragment() != null
                    || (uri.getPath() != null && !uri.getPath().isEmpty() && !uri.getPath().equals("/")))
                throw new PairingException(Failure.INVALID_CODE, "Not the address of an instance: " + text);
            return scheme + "://" + uri.getHost() + (uri.getPort() >= 0 ? ":" + uri.getPort() : "");
        } catch (URISyntaxException e) {
            throw new PairingException(Failure.INVALID_CODE, "Not the address of an instance: " + text, e);
        }
    }

    /** @return the name that is shown: the host (and the port) of the address */
    public static String nameOf(final String baseUrl) {
        final URI uri = URI.create(baseUrl);
        return uri.getHost() + (uri.getPort() >= 0 ? ":" + uri.getPort() : "");
    }

    private void requireConfigured() {
        if (!cipher.isConfigured())
            throw new PairingException(Failure.NOT_CONFIGURED, "raoa.peer.secret is not configured");
    }

    /**
     * Makes a code for another instance to hand in.
     *
     * @param ownBaseUrl
     *            the address of this instance as the other one can reach it
     */
    public Mono<Invitation> invite(final String ownBaseUrl) {
        return Mono.defer(() -> {
            requireConfigured();
            final String baseUrl = normalizeBaseUrl(ownBaseUrl);
            final String secret = Peer.newToken();
            final Instant validUntil = clock.instant().plus(INVITATION_VALIDITY);
            return peers
                    .saveInvitation(
                            PairingInvitation.builder().id(Peer.hashToken(secret)).validUntil(validUntil).build())
                    .thenReturn(new Invitation(new Code(baseUrl, secret).encode(), validUntil));
        });
    }

    /**
     * An instance hands in a code that this one issued. Both get a token for logging in to the other.
     *
     * @throws PairingException
     *             (as an error of the Mono) the code is wrong, used or expired
     */
    public Mono<PeerTransport.RedeemResponse> redeem(final PeerTransport.RedeemRequest request) {
        return Mono.defer(() -> {
            requireConfigured();
            if (request.secret() == null || request.peerId() == null || request.token() == null
                    || request.token().length() < 20)
                throw new PairingException(Failure.REJECTED, "Incomplete request");
            final String otherBaseUrl = normalizeBaseUrl(request.baseUrl());
            return peers.consumeInvitation(request.secret()).flatMap(valid -> {
                if (!valid)
                    return Mono.error(new PairingException(Failure.REJECTED, "Unknown or expired code"));
                final UUID id = UUID.randomUUID();
                final String token = Peer.newToken();
                return peers
                        .save(Peer.builder().id(id).name(nameOf(otherBaseUrl)).baseUrl(otherBaseUrl)
                                .inboundTokenHash(Peer.hashToken(token)).remoteId(request.peerId())
                                .outboundToken(cipher.encrypt(request.token())).createdAt(clock.instant()).build())
                        .doOnNext(peer -> log.info("Paired with {}", peer.getName()))
                        .thenReturn(new PeerTransport.RedeemResponse(id, token));
            });
        });
    }

    /**
     * Hands in a code of another instance.
     *
     * @param ownBaseUrl
     *            the address of this instance as the other one can reach it
     *
     * @return the new pairing
     */
    public Mono<Peer> accept(final String code, final String ownBaseUrl) {
        return Mono.defer(() -> {
            requireConfigured();
            final Code decoded = Code.decode(code);
            final String own = normalizeBaseUrl(ownBaseUrl);
            final UUID id = UUID.randomUUID();
            final String token = Peer.newToken();
            return transport
                    .redeem(decoded.baseUrl(), new PeerTransport.RedeemRequest(decoded.secret(), own, id, token))
                    .flatMap(answer -> peers
                            .save(Peer.builder().id(id).name(nameOf(decoded.baseUrl())).baseUrl(decoded.baseUrl())
                                    .inboundTokenHash(Peer.hashToken(token)).remoteId(answer.peerId())
                                    .outboundToken(cipher.encrypt(answer.token())).createdAt(clock.instant()).build()))
                    .doOnNext(peer -> log.info("Paired with {}", peer.getName()));
        });
    }

    /** Asks the other instance of a pairing for its status. */
    public Mono<PeerTransport.Status> status(final Peer peer) {
        return Mono.defer(() -> {
            requireConfigured();
            final String token;
            try {
                token = cipher.decrypt(peer.getOutboundToken());
            } catch (IllegalStateException e) {
                throw new PairingException(Failure.NOT_CONFIGURED, "The token cannot be read", e);
            }
            return transport.status(peer.getBaseUrl(), peer.getRemoteId(), token);
        });
    }
}

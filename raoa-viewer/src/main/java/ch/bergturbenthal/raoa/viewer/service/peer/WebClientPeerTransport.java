package ch.bergturbenthal.raoa.viewer.service.peer;

import java.time.Duration;
import java.util.UUID;
import org.springframework.http.HttpHeaders;
import org.springframework.http.MediaType;
import org.springframework.stereotype.Component;
import org.springframework.web.reactive.function.client.WebClient;
import org.springframework.web.reactive.function.client.WebClientResponseException;
import reactor.core.publisher.Mono;

@Component
public class WebClientPeerTransport implements PeerTransport {
    private static final Duration TIMEOUT = Duration.ofSeconds(15);
    private final WebClient client = WebClient.builder().build();

    private static PairingException failed(final Throwable ex) {
        if (ex instanceof PairingException pairing)
            return pairing;
        if (ex instanceof WebClientResponseException response && response.getStatusCode().is4xxClientError())
            return new PairingException(PairingException.Failure.REJECTED,
                    "The other instance answered " + response.getStatusCode().value(), ex);
        return new PairingException(PairingException.Failure.UNREACHABLE, "The other instance gave no answer", ex);
    }

    @Override
    public Mono<RedeemResponse> redeem(final String baseUrl, final RedeemRequest request) {
        return client.post().uri(baseUrl + "/rest/pairing/redeem").contentType(MediaType.APPLICATION_JSON)
                .bodyValue(request).retrieve().bodyToMono(RedeemResponse.class).timeout(TIMEOUT)
                .onErrorMap(WebClientPeerTransport::failed);
    }

    @Override
    public Mono<Status> status(final String baseUrl, final UUID peerId, final String token) {
        return client.get().uri(baseUrl + "/rest/peer/status")
                .headers(headers -> headers.setBasicAuth(peerId.toString(), token))
                .header(HttpHeaders.ACCEPT, MediaType.APPLICATION_JSON_VALUE).retrieve().bodyToMono(Status.class)
                .timeout(TIMEOUT).onErrorMap(WebClientPeerTransport::failed);
    }
}

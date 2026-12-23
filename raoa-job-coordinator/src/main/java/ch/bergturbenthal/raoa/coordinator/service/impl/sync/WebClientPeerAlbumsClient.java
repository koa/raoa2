package ch.bergturbenthal.raoa.coordinator.service.impl.sync;

import ch.bergturbenthal.raoa.elastic.model.PeerSyncState.Problem;
import ch.bergturbenthal.raoa.libs.sync.AlbumHead;
import java.time.Duration;
import java.util.List;
import java.util.UUID;
import org.springframework.http.HttpHeaders;
import org.springframework.http.MediaType;
import org.springframework.stereotype.Component;
import org.springframework.web.reactive.function.client.WebClient;
import org.springframework.web.reactive.function.client.WebClientRequestException;
import org.springframework.web.reactive.function.client.WebClientResponseException;

@Component
public class WebClientPeerAlbumsClient implements PeerAlbumsClient {
    /** the other instance reads its album list from the disk, which takes a while for hundreds of albums */
    private static final Duration TIMEOUT = Duration.ofMinutes(3);
    private final WebClient client = WebClient.builder()
            .codecs(codecs -> codecs.defaultCodecs().maxInMemorySize(32 * 1024 * 1024)).build();

    @Override
    public List<AlbumHead> albums(final String baseUrl, final UUID peerId, final String token) throws ProblemException {
        try {
            return client.get().uri(baseUrl + "/rest/peer/albums")
                    .headers(headers -> headers.setBasicAuth(peerId.toString(), token))
                    .header(HttpHeaders.ACCEPT, MediaType.APPLICATION_JSON_VALUE).retrieve().bodyToFlux(AlbumHead.class)
                    .collectList().block(TIMEOUT);
        } catch (RuntimeException e) {
            final Throwable cause = e.getCause() != null && e.getClass().getName().contains("ReactiveException")
                    ? e.getCause()
                    : e;
            if (cause instanceof WebClientResponseException response) {
                final int status = response.getStatusCode().value();
                if (status == 401 || status == 403)
                    throw new ProblemException(Problem.REJECTED, "The other instance answered " + status, cause);
                if (status == 502 || status == 503 || status == 504)
                    throw new ProblemException(Problem.UNREACHABLE, "The other instance answered " + status, cause);
                throw new ProblemException(Problem.ERROR, "The other instance answered " + status, cause);
            }
            if (cause instanceof WebClientRequestException || cause instanceof java.util.concurrent.TimeoutException
                    || e instanceof IllegalStateException && String.valueOf(e.getMessage()).contains("Timeout"))
                throw new ProblemException(Problem.UNREACHABLE, "The other instance gave no answer", cause);
            throw new ProblemException(Problem.ERROR, String.valueOf(cause.getMessage()), cause);
        }
    }
}

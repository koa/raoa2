package ch.bergturbenthal.raoa.coordinator.service.impl.sync;

import ch.bergturbenthal.raoa.elastic.model.PeerSyncState.Problem;
import ch.bergturbenthal.raoa.libs.sync.AlbumHead;
import ch.bergturbenthal.raoa.libs.sync.ChangeNotice;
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
    /** a notice is a few bytes: an instance that does not answer soon is not reachable */
    private static final Duration NOTICE_TIMEOUT = Duration.ofSeconds(20);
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
            throw problemOf(e);
        }
    }

    @Override
    public void notifyChange(final String baseUrl, final UUID peerId, final String token, final List<UUID> albums)
            throws ProblemException {
        try {
            final List<UUID> named = albums.size() > ChangeNotice.MAX_ALBUMS
                    ? albums.subList(0, ChangeNotice.MAX_ALBUMS)
                    : albums;
            client.post().uri(baseUrl + "/rest/peer/changed")
                    .headers(headers -> headers.setBasicAuth(peerId.toString(), token))
                    .contentType(MediaType.APPLICATION_JSON).bodyValue(new ChangeNotice(named)).retrieve()
                    .toBodilessEntity().block(NOTICE_TIMEOUT);
        } catch (RuntimeException e) {
            throw problemOf(e);
        }
    }

    private static ProblemException problemOf(final RuntimeException e) {
        final Throwable cause = e.getCause() != null && e.getClass().getName().contains("ReactiveException")
                ? e.getCause()
                : e;
        if (cause instanceof WebClientResponseException response) {
            final int status = response.getStatusCode().value();
            if (status == 401 || status == 403)
                return new ProblemException(Problem.REJECTED, "The other instance answered " + status, cause);
            if (status == 502 || status == 503 || status == 504)
                return new ProblemException(Problem.UNREACHABLE, "The other instance answered " + status, cause);
            return new ProblemException(Problem.ERROR, "The other instance answered " + status, cause);
        }
        if (cause instanceof WebClientRequestException || cause instanceof java.util.concurrent.TimeoutException
                || e instanceof IllegalStateException && String.valueOf(e.getMessage()).contains("Timeout"))
            return new ProblemException(Problem.UNREACHABLE, "The other instance gave no answer", cause);
        return new ProblemException(Problem.ERROR, String.valueOf(cause.getMessage()), cause);
    }
}

package ch.bergturbenthal.raoa.coordinator.service.impl.sync;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertTrue;

import ch.bergturbenthal.raoa.libs.sync.AlbumHead;
import java.nio.charset.StandardCharsets;
import java.time.Instant;
import java.util.List;
import java.util.UUID;
import org.junit.jupiter.api.Test;
import org.springframework.http.HttpStatus;
import org.springframework.http.MediaType;
import org.springframework.web.reactive.function.client.ClientResponse;
import org.springframework.web.reactive.function.client.WebClient;
import tools.jackson.databind.json.JsonMapper;

/** The answer of {@code /rest/peer/albums} is read by the coordinator of another version: both ways must work. */
class AlbumHeadJsonTest {
    private static List<AlbumHead> read(final String json) {
        // the same codecs as the client of the coordinator
        final WebClient client = WebClient.builder()
                .exchangeFunction(request -> reactor.core.publisher.Mono.just(ClientResponse.create(HttpStatus.OK)
                        .header("Content-Type", MediaType.APPLICATION_JSON_VALUE)
                        .body(new String(json.getBytes(StandardCharsets.UTF_8), StandardCharsets.UTF_8)).build()))
                .build();
        return client.get().uri("http://localhost/x").retrieve().bodyToFlux(AlbumHead.class).collectList().block();
    }

    @Test
    void readsTheAnswerOfAnInstanceThatDoesNotTellAboutRepacking() {
        final UUID id = UUID.randomUUID();
        final List<AlbumHead> heads = read(
                "[{\"id\":\"" + id + "\",\"path\":\"a/b\",\"head\":\"abc\",\"headTime\":\"2026-12-01T00:00:00Z\"}]");
        assertEquals(1, heads.size());
        assertEquals(id, heads.get(0).id());
        assertFalse(heads.get(0).beingRepacked());
    }

    @Test
    void readsWhatTheOtherInstanceTold() {
        final UUID id = UUID.randomUUID();
        final List<AlbumHead> heads = read("[{\"id\":\"" + id
                + "\",\"path\":\"a/b\",\"head\":\"abc\",\"headTime\":\"2026-12-01T00:00:00Z\",\"repacking\":true}]");
        assertTrue(heads.get(0).beingRepacked());
    }

    @Test
    void writesOnlyTheFieldsOfTheRecord() {
        final String json = JsonMapper.builder().findAndAddModules().build().writeValueAsString(
                new AlbumHead(UUID.randomUUID(), "a/b", "abc", Instant.parse("2026-12-01T00:00:00Z"), true, null));
        assertTrue(json.contains("\"repacking\":true"), json);
        // the helper method is not a property of its own
        assertFalse(json.contains("beingRepacked"), json);
    }
}

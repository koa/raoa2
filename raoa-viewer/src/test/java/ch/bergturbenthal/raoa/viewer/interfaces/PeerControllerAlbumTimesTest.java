package ch.bergturbenthal.raoa.viewer.interfaces;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertThrows;

import ch.bergturbenthal.raoa.elastic.model.AlbumData;
import ch.bergturbenthal.raoa.libs.sync.AlbumHead;
import java.time.Instant;
import java.util.List;
import java.util.UUID;
import org.junit.jupiter.api.Test;
import reactor.core.publisher.Flux;

class PeerControllerAlbumTimesTest {
    private static final Instant LAST_COMMIT = Instant.parse("2026-12-20T00:00:00Z");
    private static final Instant ALBUM_TIME = Instant.parse("2014-06-01T12:00:00Z");

    private static AlbumHead head(final UUID id, final String path) {
        return new AlbumHead(id, path, "abc", LAST_COMMIT);
    }

    private static AlbumData data(final UUID id, final Instant createTime) {
        return AlbumData.builder().repositoryId(id).name("x").createTime(createTime).build();
    }

    @Test
    void offersOnlyAlbumsOfTheIndexWithTheTimestampTheyAreSortedBy() {
        final UUID old = UUID.randomUUID();
        final UUID unread = UUID.randomUUID();
        final UUID withoutPhotos = UUID.randomUUID();
        final UUID meta = UUID.randomUUID();
        final List<AlbumHead> heads = PeerController.withAlbumTimes(List.of(head(old, "2014/old"),
                head(unread, "2026/unread"), head(withoutPhotos, "2026/empty"), head(meta, ".meta")),
                Flux.just(data(old, ALBUM_TIME), data(withoutPhotos, null)));

        assertEquals(List.of(old, withoutPhotos, meta), heads.stream().map(AlbumHead::id).toList());
        assertEquals(ALBUM_TIME, heads.get(0).albumTime());
        assertEquals(ALBUM_TIME, heads.get(0).age());
        // no photos, no time: the last commit counts; the metadata repository is not in the index and is offered
        assertNull(heads.get(1).albumTime());
        assertEquals(LAST_COMMIT, heads.get(1).age());
        assertEquals(LAST_COMMIT, heads.get(2).age());
    }

    @Test
    void anIndexThatCannotBeReadMakesTheRequestFailInsteadOfOfferingEverything() {
        final List<AlbumHead> heads = List.of(head(UUID.randomUUID(), "a/b"));
        assertThrows(IllegalStateException.class,
                () -> PeerController.withAlbumTimes(heads, Flux.error(new IllegalStateException("index down"))));
    }
}

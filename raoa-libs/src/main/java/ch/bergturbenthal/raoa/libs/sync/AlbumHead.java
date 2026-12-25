package ch.bergturbenthal.raoa.libs.sync;

import ch.bergturbenthal.raoa.libs.service.AlbumList;
import ch.bergturbenthal.raoa.libs.service.GitAccess;
import ch.bergturbenthal.raoa.libs.service.impl.TransferLease;
import java.time.Instant;
import java.util.List;
import java.util.Map;
import java.util.UUID;
import lombok.extern.slf4j.Slf4j;
import org.eclipse.jgit.lib.ObjectId;
import org.eclipse.jgit.lib.Repository;
import org.eclipse.jgit.revwalk.RevWalk;
import reactor.core.publisher.Flux;
import reactor.core.publisher.Mono;

/**
 * What an instance tells a paired one about an album: where it is ({@link #path}, without {@code .git}), its id (the
 * one of {@code /git/<id>}) and the commit that {@code master} points to. One answer for all albums replaces the
 * request per album that the old sync script made.
 *
 * @param head
 *            commit id of {@code master}; null for an album without a commit
 * @param headTime
 *            time of that commit; null without a commit
 * @param repacking
 *            the repack job of that instance works on the album at the moment, so a transfer would be refused (503);
 *            null from an instance that does not tell (older version): it counts as not repacking
 * @param albumTime
 *            the timestamp by which the album is sorted (the average time of its photos, {@code AlbumData.createTime}
 *            in the index of that instance), which a later change (cover, tags, fetched results, a merge) does not
 *            move, unlike {@link #headTime}; an instance offers only the albums of its index, so it is null only for an
 *            album without photos, the metadata repository, or from an instance of an older version: {@link #age()}
 *            then falls back to the time of the last commit
 */
public record AlbumHead(UUID id, String path, String head, Instant headTime, Boolean repacking, Instant albumTime) {
    public AlbumHead(final UUID id, final String path, final String head, final Instant headTime) {
        this(id, path, head, headTime, null, null);
    }

    /**
     * The time by which an album counts as old or new in the selection: its timestamp (the one it is sorted by), else
     * (the other instance does not tell) the last change. Not a bean property.
     */
    public Instant age() {
        return albumTime != null ? albumTime : headTime;
    }

    public AlbumHead withAlbumTime(final Instant time) {
        return new AlbumHead(id, path, head, headTime, repacking, time);
    }

    /**
     * What an instance offers to a paired one, the one rule for the list ({@code PeerController}) and the notices
     * ({@code PeerChangeNotifier}): only the albums that its index knows, each with the timestamp it is sorted by (the
     * selection of the other instance goes by it, not by the last commit, which any later change moves); an album that
     * the poller has not read yet is not offered. The metadata repository is no album of the index and is always
     * offered.
     *
     * @param index
     *            album id to its timestamp (null for an album without photos: the last commit counts for it)
     */
    public static List<AlbumHead> offered(final List<AlbumHead> heads, final Map<UUID, Instant> index) {
        return heads.stream()
                .filter(head -> AlbumSynchronizer.META_PATH.equals(head.path()) || index.containsKey(head.id()))
                .map(head -> head.withAlbumTime(index.get(head.id()))).toList();
    }

    /** The other instance said that it repacks the album now (not guessed from an error). Not a bean property. */
    public boolean beingRepacked() {
        return Boolean.TRUE.equals(repacking);
    }

    /** All albums of the list, an album that cannot be read is left out (and logged). */
    @Slf4j
    public static final class Reader {
        private Reader() {
        }

        public static Flux<AlbumHead> read(final AlbumList albumList) {
            return albumList.listAlbums().flatMap(found -> head(found).onErrorResume(ex -> {
                log.warn("Cannot read the head of album " + found.getAlbumId(), ex);
                return Mono.empty();
            }), 4);
        }

        private static Mono<AlbumHead> head(final AlbumList.FoundAlbum found) {
            final GitAccess access = found.getAccess();
            access.forgetCachedState();
            return Mono.zip(access.getFullPath(), access.getRepository()).map(tuple -> {
                final Repository repository = tuple.getT2();
                final boolean repacking = TransferLease.repackRunning(repository.getDirectory().toPath(),
                        Instant.now());
                try {
                    final ObjectId head = repository.resolve("refs/heads/master");
                    if (head == null)
                        return new AlbumHead(found.getAlbumId(), tuple.getT1(), null, null, repacking, null);
                    try (RevWalk walk = new RevWalk(repository)) {
                        return new AlbumHead(found.getAlbumId(), tuple.getT1(), head.name(),
                                Instant.ofEpochSecond(walk.parseCommit(head).getCommitTime()), repacking, null);
                    }
                } catch (java.io.IOException e) {
                    throw new java.io.UncheckedIOException(e);
                }
            });
        }
    }
}

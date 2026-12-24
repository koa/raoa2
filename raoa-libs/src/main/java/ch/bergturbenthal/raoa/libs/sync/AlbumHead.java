package ch.bergturbenthal.raoa.libs.sync;

import ch.bergturbenthal.raoa.libs.service.AlbumList;
import ch.bergturbenthal.raoa.libs.service.GitAccess;
import ch.bergturbenthal.raoa.libs.service.impl.TransferLease;
import java.time.Instant;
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
 */
public record AlbumHead(UUID id, String path, String head, Instant headTime, Boolean repacking) {
    public AlbumHead(final UUID id, final String path, final String head, final Instant headTime) {
        this(id, path, head, headTime, null);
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
                        return new AlbumHead(found.getAlbumId(), tuple.getT1(), null, null, repacking);
                    try (RevWalk walk = new RevWalk(repository)) {
                        return new AlbumHead(found.getAlbumId(), tuple.getT1(), head.name(),
                                Instant.ofEpochSecond(walk.parseCommit(head).getCommitTime()), repacking);
                    }
                } catch (java.io.IOException e) {
                    throw new java.io.UncheckedIOException(e);
                }
            });
        }
    }
}

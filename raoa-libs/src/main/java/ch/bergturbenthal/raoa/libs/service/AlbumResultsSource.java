package ch.bergturbenthal.raoa.libs.service;

import reactor.core.publisher.Mono;

/**
 * Data of an external source that is kept in a hidden file of the album (results of competitions, riders). The
 * coordinator keeps it up to date ({@link #refreshIfDue}); everybody else only reads what is stored ({@link #read}), so
 * a query never changes an album.
 */
public interface AlbumResultsSource {
    /** Short name for logs. */
    String name();

    /**
     * The stored data of the album as JSON text; empty if the album has no label for this source or nothing is stored.
     */
    Mono<String> read(GitAccess album);

    /** Asks the source if its schedule says so and stores news; returns the stored data afterwards. */
    Mono<String> refreshIfDue(GitAccess album);

    /**
     * Asks the source now, whatever the schedule says (an administrator wants the data faster); returns the stored data
     * afterwards, empty if the album has no label for this source or the source has nothing.
     */
    Mono<String> refreshNow(GitAccess album);
}
